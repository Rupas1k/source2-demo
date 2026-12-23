use super::{BitsReader, MessageReader, SeekableReader, SliceReader};
use crate::error::ParserError;
use crate::proto::{CDemoFullPacket, CDemoPacket, EDemoCommands, Message};
use std::io::{Read, Seek, SeekFrom};
use std::{borrow::Cow, ops::Range};

/// Location of one outer command in the original replay.
#[derive(Debug, Clone)]
pub struct Command {
    /// Recorded tick, including -1 for sign-on.
    pub tick: i32,
    /// Numeric wire identifier.
    pub id: u32,
    /// Whether the stored payload uses Snappy compression.
    pub compressed: bool,
    /// Byte range of the stored payload, relative to the replay start.
    pub range: Range<usize>,
}

impl Command {
    /// Whether the command can contain packet messages.
    pub fn is_packet(&self) -> bool {
        matches!(
            EDemoCommands::try_from(self.id as i32),
            Ok(EDemoCommands::DemPacket
                | EDemoCommands::DemSignonPacket
                | EDemoCommands::DemFullPacket)
        )
    }

    /// Fetch this command from a seekable replay, decompressing it if needed.
    pub fn read_payload(&self, mut reader: impl Read + Seek) -> Result<Vec<u8>, ParserError> {
        reader.seek(SeekFrom::Start(self.range.start as u64))?;
        let mut bytes = vec![0; self.range.len()];
        reader.read_exact(&mut bytes)?;
        Ok(decode_payload(Cow::Owned(bytes), self.compressed)?.into_owned())
    }

    /// Read this command from the replay used to build the index.
    pub fn payload<'a>(&self, file: &'a [u8]) -> Result<Cow<'a, [u8]>, ParserError> {
        let data = file
            .get(self.range.clone())
            .ok_or(ParserError::InvalidFrame("command range outside replay"))?;
        decode_payload(Cow::Borrowed(data), self.compressed)
    }
}

pub(super) fn decode_payload(
    data: Cow<'_, [u8]>,
    compressed: bool,
) -> Result<Cow<'_, [u8]>, ParserError> {
    if compressed {
        Ok(Cow::Owned(snap::raw::Decoder::new().decompress_vec(&data)?))
    } else {
        Ok(data)
    }
}

pub struct CommandHeader {
    pub id: u32,
    pub compressed: bool,
    pub tick: u32,
    pub size: u32,
}

impl CommandHeader {
    pub fn read(reader: &mut impl BitsReader) -> Self {
        Self::new(
            reader.read_var_u32(),
            reader.read_var_u32(),
            reader.read_var_u32(),
        )
    }

    pub(super) fn new(flags: u32, tick: u32, size: u32) -> Self {
        let compression = EDemoCommands::DemIsCompressed as u32;
        Self {
            id: flags & !compression,
            compressed: flags & compression != 0,
            tick,
            size,
        }
    }
}

struct FullPacket {
    tick: u32,
    offset: usize,
}

pub(crate) struct FullPacketIndex {
    packets: Vec<FullPacket>,
    next_offset: Option<usize>,
}

impl Default for FullPacketIndex {
    fn default() -> Self {
        Self {
            packets: Vec::new(),
            next_offset: Some(16),
        }
    }
}

impl FullPacketIndex {
    pub(crate) fn offset(&self, index: usize) -> usize {
        self.packets[index].offset
    }

    pub(crate) fn before(
        &mut self,
        reader: &mut impl MessageReader,
        target: u32,
    ) -> Result<Range<usize>, ParserError> {
        let position = reader.command_position();
        if self
            .packets
            .last()
            .is_none_or(|packet| packet.tick < target)
        {
            if let Some(offset) = self.next_offset.take() {
                let indexed = self.packets.len();
                let scan = reader
                    .seek_command(offset)
                    .and_then(|_| self.scan_until(reader, target));
                if let Err(error) = scan {
                    self.packets.truncate(indexed);
                    self.next_offset = Some(offset);
                    reader.seek_command(position)?;
                    return Err(error);
                }
                reader.seek_command(position)?;
            }
        }
        let end = self.packets.partition_point(|packet| packet.tick < target);
        let start = self.packets[..end].partition_point(|packet| packet.offset < position);
        Ok(start..end)
    }

    fn scan_until(
        &mut self,
        reader: &mut impl MessageReader,
        target: u32,
    ) -> Result<(), ParserError> {
        loop {
            let offset = reader.command_position();
            let Some(header) = reader.next_header()? else {
                break;
            };
            if header.id == EDemoCommands::DemStop as u32 {
                break;
            }
            let end = reader
                .command_position()
                .checked_add(header.size as usize)
                .ok_or(ParserError::InvalidFrame("truncated demo command"))?;
            if header.id == EDemoCommands::DemFullPacket as u32 {
                self.packets.push(FullPacket {
                    tick: header.tick,
                    offset,
                });
                if header.tick >= target {
                    self.next_offset = Some(end);
                    break;
                }
            }
            reader.seek_command(end)?;
        }
        Ok(())
    }
}

/// Index the commands of a correctly encoded seekable replay.
pub fn commands_from_reader(mut stream: impl Read + Seek) -> Result<Vec<Command>, ParserError> {
    let len = usize::try_from(stream.seek(SeekFrom::End(0))?)
        .map_err(|_| ParserError::InvalidFrame("replay exceeds addressable size"))?;
    stream.rewind()?;
    index_commands(SeekableReader::new(stream)?, len)
}

/// Index command headers in file order without decompressing their payloads.
/// Command headers are assumed to be correctly encoded.
pub fn commands(file: &[u8]) -> Result<Vec<Command>, ParserError> {
    index_commands(SliceReader::new(file), file.len())
}

fn index_commands(mut reader: impl MessageReader, len: usize) -> Result<Vec<Command>, ParserError> {
    if len < 16 {
        return Err(ParserError::WrongMagic);
    }
    let mut magic = Vec::new();
    reader.read_frame_into(8, &mut magic)?;
    if magic != b"PBDEMS2\0" {
        return Err(ParserError::WrongMagic);
    }
    reader.seek_command(16)?;
    let mut result = Vec::new();
    while let Some(header) = reader.next_header()? {
        let pos = reader.command_position();
        let end = pos
            .checked_add(header.size as usize)
            .filter(|end| *end <= len)
            .ok_or(ParserError::InvalidFrame("truncated demo command"))?;
        result.push(Command {
            tick: header.tick as i32,
            id: header.id,
            compressed: header.compressed,
            range: pos..end,
        });
        reader.seek_command(end)?;
    }
    Ok(result)
}

/// A packet message before game-specific ID dispatch.
#[derive(Debug)]
pub struct PacketMessage {
    /// Numeric wire ID, including IDs unknown to this library.
    pub id: u32,
    /// Original protobuf payload.
    pub payload: Vec<u8>,
}

/// Borrow the common CDemoPacket layout (field 3, length-delimited).
/// Use Prost for packets with additional fields or alternate field ordering.
pub(crate) fn packet_payload(payload: &[u8]) -> Result<Cow<'_, [u8]>, ParserError> {
    if let Some(mut data) = payload.strip_prefix(&[0x1a]) {
        let size = source2_demo_protobufs::prost::decode_length_delimiter(&mut data)?;
        if size == data.len() {
            return Ok(Cow::Borrowed(data));
        }
    }
    Ok(Cow::Owned(
        CDemoPacket::decode(payload)?.data.unwrap_or_default(),
    ))
}

/// Decode a packet-bearing command and return its contained packet bytes.
pub fn packet_data(id: u32, payload: &[u8]) -> Result<Option<Vec<u8>>, ParserError> {
    let packet = match EDemoCommands::try_from(id as i32) {
        Ok(EDemoCommands::DemPacket | EDemoCommands::DemSignonPacket) => {
            Some(CDemoPacket::decode(payload)?)
        }
        Ok(EDemoCommands::DemFullPacket) => CDemoFullPacket::decode(payload)?.packet,
        _ => None,
    };
    Ok(packet.map(|p| p.data.unwrap_or_default()))
}

/// Iterate over packet IDs in wire order without copying message payloads.
pub fn packet_message_ids(data: &[u8]) -> impl Iterator<Item = Result<u32, ParserError>> + '_ {
    let mut reader = SliceReader::new(data);
    let mut finished = false;
    std::iter::from_fn(move || {
        if finished {
            return None;
        }
        match reader.packet_header() {
            Ok(Some((id, size))) => {
                reader.skip_payload(size);
                Some(Ok(id))
            }
            result => {
                finished = true;
                result.err().map(Err)
            }
        }
    })
}

/// Iterate over framed packet messages in wire order.
/// Message headers are assumed to be correctly encoded. A short payload terminates the iterator.
pub fn packet_messages(
    data: &[u8],
) -> impl Iterator<Item = Result<PacketMessage, ParserError>> + '_ {
    let mut reader = SliceReader::new(data);
    let mut failed = false;
    std::iter::from_fn(move || {
        if failed {
            return None;
        }
        let mut payload = Vec::new();
        match reader.read_packet_message_into(&mut payload) {
            Ok(Some(id)) => Some(Ok(PacketMessage { id, payload })),
            Ok(None) => None,
            Err(error) => {
                failed = true;
                Some(Err(error))
            }
        }
    })
}
