use super::packet::PacketDataRewrite;
use super::{DemoWriter, MessageRewrite, RawDemoMessage, RewriteInterests};
use crate::error::ParserError;
use crate::parser::DemoCommands;
use crate::proto::{
    CDemoClassInfo, CDemoFullPacket, CDemoPacket, CDemoSendTables, CDemoStringTables,
    EDemoCommands, Message,
};
use crate::stream::reader::{BitsReader, MessageReader};
use std::borrow::Cow;
use std::io::{Seek, Write};

fn command_payload(
    message: &RawDemoMessage,
    replacement: Option<Vec<u8>>,
) -> Result<Cow<'_, [u8]>, ParserError> {
    match replacement {
        Some(bytes) => Ok(Cow::Owned(bytes)),
        None => Ok(Cow::Borrowed(message.payload()?)),
    }
}

impl<'a, R, W> DemoWriter<'a, R, W>
where
    R: BitsReader + MessageReader,
    W: Write + Seek,
{
    pub(crate) fn write_demo_command(
        &mut self,
        message: &RawDemoMessage,
        payload: Option<Vec<u8>>,
    ) -> Result<(), ParserError> {
        match message.msg_type {
            EDemoCommands::DemPacket | EDemoCommands::DemSignonPacket => {
                self.write_dem_packet(message, payload)?;
            }
            EDemoCommands::DemFullPacket => {
                self.write_dem_full_packet(message, payload)?;
            }
            EDemoCommands::DemSendTables if self.needs_class_metadata() => {
                self.write_dem_send_tables(message, payload)?;
            }
            EDemoCommands::DemClassInfo if self.needs_class_metadata() => {
                self.write_dem_class_info(message, payload)?;
            }
            EDemoCommands::DemStringTables => {
                self.write_dem_string_tables(message, payload)?;
            }
            _ => {
                self.write_message_or_raw(message, payload.as_deref())?;
            }
        }

        Ok(())
    }

    fn write_dem_packet(
        &mut self,
        message: &RawDemoMessage,
        payload: Option<Vec<u8>>,
    ) -> Result<(), ParserError> {
        if !self.needs_packet_scan() {
            self.write_message_or_raw(message, payload.as_deref())?;
            return Ok(());
        }

        let can_write_raw = payload.is_none();
        let payload = command_payload(message, payload)?;
        let mut packet = CDemoPacket::decode(payload.as_ref())?;
        let rewritten = self.rewrite_packet_data_if_changed(
            message.tick,
            packet.data(),
            self.needs_packet_state(),
        )?;
        match rewritten {
            PacketDataRewrite::Unchanged if can_write_raw => {
                self.write_raw_demo_message(
                    message.msg_type,
                    message.tick,
                    message.raw_payload.as_slice(),
                    message.compressed,
                )?;
                return Ok(());
            }
            PacketDataRewrite::Unchanged => {}
            PacketDataRewrite::Changed(rewritten) => packet.data = Some(rewritten),
        }

        let packet_bytes = packet.encode_to_vec();
        self.write_demo_message_with_compression(
            message.msg_type,
            message.tick,
            &packet_bytes,
            message.compressed,
        )
    }

    fn write_dem_full_packet(
        &mut self,
        message: &RawDemoMessage,
        payload: Option<Vec<u8>>,
    ) -> Result<(), ParserError> {
        if !self.needs_packet_scan() && !self.needs_demo_string_table_scan() {
            self.write_message_or_raw(message, payload.as_deref())?;
            return Ok(());
        }

        let can_write_raw = payload.is_none();
        let payload = command_payload(message, payload)?;
        let mut full = CDemoFullPacket::decode(payload.as_ref())?;
        let should_process =
            self.parser.context.last_full_packet_tick == u32::MAX || self.parser.skip_deltas;
        let mut changed = false;

        if let Some(table) = full.string_table.take() {
            if self.needs_demo_string_table_scan() {
                if let Some((rewritten, table_changed)) =
                    self.rewrite_string_tables(message.tick, table)?
                {
                    if should_process && self.needs_demo_string_table_state() {
                        self.parser.dem_string_tables(rewritten.clone())?;
                    }
                    full.string_table = Some(rewritten);
                    changed |= table_changed;
                } else {
                    changed = true;
                }
            } else {
                full.string_table = Some(table);
            }
        }

        if let Some(packet) = full.packet.as_mut() {
            if self.needs_packet_scan() {
                let rewritten = self.rewrite_packet_data_if_changed(
                    message.tick,
                    packet.data(),
                    should_process && self.needs_packet_state(),
                )?;
                if let PacketDataRewrite::Changed(rewritten) = rewritten {
                    packet.data = Some(rewritten);
                    changed = true;
                }
            }
        }

        self.parser.context.last_full_packet_tick = message.tick;
        if can_write_raw && !changed {
            self.write_raw_demo_message(
                message.msg_type,
                message.tick,
                message.raw_payload.as_slice(),
                message.compressed,
            )?;
            return Ok(());
        }

        let full_bytes = full.encode_to_vec();
        self.write_demo_message_with_compression(
            message.msg_type,
            message.tick,
            &full_bytes,
            message.compressed,
        )
    }

    fn write_dem_send_tables(
        &mut self,
        message: &RawDemoMessage,
        payload: Option<Vec<u8>>,
    ) -> Result<(), ParserError> {
        let can_write_raw = payload.is_none();
        let payload = command_payload(message, payload)?;
        let msg = CDemoSendTables::decode(payload.as_ref())?;
        self.parser.dem_send_tables(msg)?;
        if can_write_raw {
            return self.write_raw_demo_message(
                message.msg_type,
                message.tick,
                message.raw_payload.as_slice(),
                message.compressed,
            );
        }
        self.write_demo_message_with_compression(
            message.msg_type,
            message.tick,
            &payload,
            message.compressed,
        )
    }

    fn write_dem_class_info(
        &mut self,
        message: &RawDemoMessage,
        payload: Option<Vec<u8>>,
    ) -> Result<(), ParserError> {
        let can_write_raw = payload.is_none();
        let payload = command_payload(message, payload)?;
        let msg = CDemoClassInfo::decode(payload.as_ref())?;
        self.parser.dem_class_info(msg)?;
        if can_write_raw {
            return self.write_raw_demo_message(
                message.msg_type,
                message.tick,
                message.raw_payload.as_slice(),
                message.compressed,
            );
        }
        self.write_demo_message_with_compression(
            message.msg_type,
            message.tick,
            &payload,
            message.compressed,
        )
    }

    fn write_dem_string_tables(
        &mut self,
        message: &RawDemoMessage,
        payload: Option<Vec<u8>>,
    ) -> Result<(), ParserError> {
        if !self.needs_demo_string_table_scan() {
            self.write_message_or_raw(message, payload.as_deref())?;
            return Ok(());
        }

        let can_write_raw = payload.is_none();
        let payload = command_payload(message, payload)?;
        let mut msg = CDemoStringTables::decode(payload.as_ref())?;
        let mut changed = false;
        if self.rewrites_entity_fields() {
            changed |= self.rewrite_instance_baselines(&mut msg)?;
        }
        changed |= self.rewrite_demo_string_table_entries(message.tick, &mut msg)?;
        let mut out_payload: Option<Vec<u8>> = None;
        let ctx = &self.parser.context;
        for mut rewriter in self
            .rewriters
            .subscribers(RewriteInterests::DEMO_STRING_TABLES)
        {
            match rewriter.rewrite_demo_string_tables(ctx, message.tick, &mut msg)? {
                MessageRewrite::Drop => return Ok(()),
                MessageRewrite::Keep => {}
                MessageRewrite::Rewrite => {
                    changed = false;
                    out_payload = Some(msg.encode_to_vec());
                }
                MessageRewrite::Replace(bytes) => {
                    msg = CDemoStringTables::decode(bytes.as_slice())?;
                    changed = false;
                    out_payload = Some(bytes);
                }
            }
        }
        let output_payload = match out_payload {
            Some(payload) => Some(payload),
            None if changed => Some(msg.encode_to_vec()),
            None if can_write_raw => None,
            None => Some(payload.into_owned()),
        };
        if self.needs_demo_string_table_state() {
            self.parser.dem_string_tables(msg)?;
        }
        if let Some(payload) = output_payload {
            self.write_demo_message_with_compression(
                message.msg_type,
                message.tick,
                &payload,
                message.compressed,
            )?;
        } else {
            self.write_raw_demo_message(
                message.msg_type,
                message.tick,
                message.raw_payload.as_slice(),
                message.compressed,
            )?;
        }
        Ok(())
    }
}
