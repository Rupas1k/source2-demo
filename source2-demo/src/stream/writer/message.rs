use super::traits::MessageWriter;
use super::write_var_u32_to_buf;
use crate::proto::EDemoCommands;
use std::io::{self, Write};

/// Writes a demo command message and returns the number of bytes emitted.
pub fn write_demo_message<W: Write + ?Sized>(
    writer: &mut W,
    msg_type: EDemoCommands,
    tick: u32,
    payload: &[u8],
) -> io::Result<usize> {
    writer.write_message(msg_type, tick, payload)
}

/// Writes a demo command message, optionally Snappy-compressing the payload.
pub fn write_demo_message_with_compression<W: Write + ?Sized>(
    writer: &mut W,
    msg_type: EDemoCommands,
    tick: u32,
    payload: &[u8],
    compressed: bool,
) -> io::Result<usize> {
    writer.write_message_with_compression(msg_type, tick, payload, compressed)
}

impl<W: Write + ?Sized> MessageWriter for W {
    fn write_message(
        &mut self,
        msg_type: EDemoCommands,
        tick: u32,
        payload: &[u8],
    ) -> io::Result<usize> {
        self.write_message_with_compression(msg_type, tick, payload, false)
    }

    fn write_message_with_compression(
        &mut self,
        msg_type: EDemoCommands,
        tick: u32,
        payload: &[u8],
        compressed: bool,
    ) -> io::Result<usize> {
        CommandEncoder::default().write(self, msg_type, tick, payload, compressed)
    }
}

#[derive(Default)]
pub(crate) struct CommandEncoder {
    header: Vec<u8>,
    compressed: Vec<u8>,
    encoder: Option<snap::raw::Encoder>,
}

impl CommandEncoder {
    pub(crate) fn write(
        &mut self,
        writer: &mut (impl Write + ?Sized),
        msg_type: EDemoCommands,
        tick: u32,
        payload: &[u8],
        compressed: bool,
    ) -> io::Result<usize> {
        let payload = if compressed {
            self.compressed
                .resize(snap::raw::max_compress_len(payload.len()), 0);
            let len = self
                .encoder
                .get_or_insert_with(snap::raw::Encoder::new)
                .compress(payload, &mut self.compressed)
                .map_err(io::Error::other)?;
            &self.compressed[..len]
        } else {
            payload
        };
        Self::write_frame(
            &mut self.header,
            writer,
            msg_type,
            tick,
            payload,
            compressed,
        )
    }

    pub(crate) fn write_raw(
        &mut self,
        writer: &mut (impl Write + ?Sized),
        msg_type: EDemoCommands,
        tick: u32,
        payload: &[u8],
        compressed: bool,
    ) -> io::Result<usize> {
        Self::write_frame(
            &mut self.header,
            writer,
            msg_type,
            tick,
            payload,
            compressed,
        )
    }

    fn write_frame(
        header: &mut Vec<u8>,
        writer: &mut (impl Write + ?Sized),
        msg_type: EDemoCommands,
        tick: u32,
        payload: &[u8],
        compressed: bool,
    ) -> io::Result<usize> {
        let cmd = msg_type as u32
            | if compressed {
                EDemoCommands::DemIsCompressed as u32
            } else {
                0
            };
        header.clear();
        write_var_u32_to_buf(header, cmd as u64);
        write_var_u32_to_buf(header, tick as u64);
        write_var_u32_to_buf(header, payload.len() as u64);
        writer.write_all(header)?;
        writer.write_all(payload)?;
        Ok(header.len() + payload.len())
    }
}
