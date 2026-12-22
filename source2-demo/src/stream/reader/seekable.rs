//! Replay commands are byte-aligned. Bit-level packet decoding uses SliceReader.

use super::framing::CommandHeader;
use super::message::decompress_into;
use super::MessageReader;
use crate::error::ParserError;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};

#[doc(hidden)]
pub struct SeekableReader<R: Read + Seek> {
    input: BufReader<R>,
    position: usize,
    compressed: Vec<u8>,
}

impl<R: Read + Seek> SeekableReader<R> {
    pub fn new(stream: R) -> std::io::Result<Self> {
        let mut input = BufReader::with_capacity(64 * 1024, stream);
        input.fill_buf()?;
        Ok(Self {
            input,
            position: 0,
            compressed: Vec::new(),
        })
    }

    #[inline]
    fn varint(&mut self) -> std::io::Result<u32> {
        let mut value = 0;
        for shift in (0..=28).step_by(7) {
            let mut byte = [0];
            self.input.read_exact(&mut byte)?;
            self.position += 1;
            value |= u32::from(byte[0] & 0x7f) << shift;
            if byte[0] < 0x80 {
                break;
            }
        }
        Ok(value)
    }
}

impl<R: Read + Seek> MessageReader for SeekableReader<R> {
    fn command_position(&self) -> usize {
        self.position
    }

    fn seek_command(&mut self, offset: usize) -> Result<(), ParserError> {
        if let Some(skip) = offset
            .checked_sub(self.position)
            .filter(|&n| n <= self.input.buffer().len())
        {
            self.input.consume(skip);
        } else if offset < self.position {
            // Rewinding a command header usually stays inside the read buffer.
            self.input
                .seek_relative(-((self.position - offset) as i64))?;
        } else {
            self.input.seek(SeekFrom::Start(offset as u64))?;
        }
        self.position = offset;
        Ok(())
    }

    fn next_header(&mut self) -> Result<Option<CommandHeader>, ParserError> {
        if self.input.fill_buf()?.is_empty() {
            return Ok(None);
        }
        Ok(Some(CommandHeader::new(
            self.varint()?,
            self.varint()?,
            self.varint()?,
        )))
    }

    fn read_frame_into(&mut self, size: u32, output: &mut Vec<u8>) -> Result<(), ParserError> {
        output.resize(size as usize, 0);
        self.input.read_exact(output)?;
        self.position += output.len();
        Ok(())
    }

    fn read_compressed_into(&mut self, size: u32, output: &mut Vec<u8>) -> Result<(), ParserError> {
        let size = size as usize;
        if self.input.buffer().len() >= size {
            decompress_into(&self.input.buffer()[..size], output)?;
            self.input.consume(size);
        } else {
            self.compressed.resize(size, 0);
            self.input.read_exact(&mut self.compressed)?;
            decompress_into(&self.compressed, output)?;
        }
        self.position += size;
        Ok(())
    }

    #[cfg(feature = "deadlock")]
    fn read_deadlock_match_details(
        &mut self,
    ) -> Result<crate::proto::CMsgMatchMetaDataContents, ParserError> {
        super::message::read_match_details(self, ParserError::MatchDetailsNotFound)
    }
}
