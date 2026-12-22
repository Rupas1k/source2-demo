use super::framing::decode_payload;
use super::traits::{MessageReader, OuterMessage};
use super::BitsReader;
use super::SliceReader;
use crate::error::ParserError;
use crate::proto::EDemoCommands;
#[cfg(feature = "deadlock")]
use crate::proto::{
    CCitadelUserMsgPostMatchDetails, CMsgMatchMetaDataContents, CitadelUserMessageIds, Message,
};
use std::borrow::Cow;
use std::cell::OnceCell;

pub(crate) struct RawDemoMessage {
    pub(crate) msg_type: EDemoCommands,
    pub(crate) tick: u32,
    pub(crate) raw_payload: Vec<u8>,
    decoded: OnceCell<Vec<u8>>,
    pub(crate) compressed: bool,
}

impl RawDemoMessage {
    // Outer and packet callbacks may inspect the same compressed command.
    pub(crate) fn payload(&self) -> Result<&[u8], ParserError> {
        if !self.compressed {
            return Ok(&self.raw_payload);
        }
        if let Some(bytes) = self.decoded.get() {
            return Ok(bytes);
        }
        let bytes = decode_payload(Cow::Borrowed(&self.raw_payload), self.compressed)?.into_owned();
        Ok(self.decoded.get_or_init(|| bytes))
    }
}

pub(crate) fn read_raw_command(
    reader: &mut impl MessageReader,
    mut raw_payload: Vec<u8>,
) -> Result<Option<RawDemoMessage>, ParserError> {
    let Some(header) = reader.next_header()? else {
        return Ok(None);
    };
    let msg_type = EDemoCommands::try_from(header.id as i32)?;
    reader.read_frame_into(header.size, &mut raw_payload)?;
    Ok(Some(RawDemoMessage {
        msg_type,
        tick: header.tick,
        compressed: header.compressed,
        raw_payload,
        decoded: OnceCell::new(),
    }))
}

#[inline]
pub(super) fn read_next_into(
    reader: &mut impl MessageReader,
    message: &mut OuterMessage,
    target_tick: u32,
) -> Result<bool, ParserError> {
    let position = reader.command_position();
    let Some(header) = reader.next_header()? else {
        return Ok(false);
    };
    // Sign-on commands use tick -1 and precede tick zero.
    if header.tick > target_tick && header.tick != u32::MAX {
        reader.seek_command(position)?;
        return Ok(false);
    }
    message.msg_type = EDemoCommands::try_from(header.id as i32)?;
    message.tick = header.tick;
    message.compressed = header.compressed;
    if header.compressed {
        reader.read_compressed_into(header.size, &mut message.buf)?;
    } else {
        reader.read_frame_into(header.size, &mut message.buf)?;
    }
    Ok(true)
}

pub(super) fn decompress_into(input: &[u8], output: &mut Vec<u8>) -> Result<(), ParserError> {
    output.resize(snap::raw::decompress_len(input)?, 0);
    snap::raw::Decoder::new().decompress(input, output)?;
    Ok(())
}

impl MessageReader for SliceReader<'_> {
    fn command_position(&self) -> usize {
        self.position()
    }
    fn seek_command(&mut self, offset: usize) -> Result<(), ParserError> {
        if offset > self.source_buffer.len() {
            return Err(ParserError::ReplayEncodingError);
        }
        self.seek(offset);
        Ok(())
    }
    fn next_header(&mut self) -> Result<Option<super::framing::CommandHeader>, ParserError> {
        Ok((self.remaining_bytes() != 0).then(|| super::framing::CommandHeader::read(self)))
    }
    fn read_frame_into(&mut self, size: u32, output: &mut Vec<u8>) -> Result<(), ParserError> {
        self.read_bytes_into(size, output);
        Ok(())
    }

    fn read_compressed_into(&mut self, size: u32, output: &mut Vec<u8>) -> Result<(), ParserError> {
        let start = self.position();
        if size as usize > self.remaining_bytes() {
            return Err(ParserError::InvalidFrame("truncated demo command"));
        }
        let end = start + size as usize;
        self.seek(end);
        decompress_into(&self.source_buffer[start..end], output)
    }
    #[cfg(feature = "deadlock")]
    fn read_deadlock_match_details(&mut self) -> Result<CMsgMatchMetaDataContents, ParserError> {
        let mut reader = SliceReader::new(self.source_buffer);
        read_match_details(&mut reader, ParserError::ReplayEncodingError)
    }
}

#[cfg(feature = "deadlock")]
pub(super) fn read_match_details(
    reader: &mut impl MessageReader,
    missing: ParserError,
) -> Result<CMsgMatchMetaDataContents, ParserError> {
    reader.seek_command(16)?;
    let mut message = OuterMessage::default();
    let mut packet_buf = Vec::new();
    while reader.read_next_into(&mut message)? {
        if message.msg_type != EDemoCommands::DemPacket {
            continue;
        }
        let data = super::packet_payload(&message.buf)?;
        let mut packet_reader = SliceReader::new(&data);
        while let Some(id) = packet_reader.read_packet_message_into(&mut packet_buf)? {
            if id == CitadelUserMessageIds::KEUserMsgPostMatchDetails as u32 {
                return Ok(CMsgMatchMetaDataContents::decode(
                    CCitadelUserMsgPostMatchDetails::decode(packet_buf.as_slice())?.match_details(),
                )?);
            }
        }
    }
    Err(missing)
}
