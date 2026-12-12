use super::{DemoWriter, MessageRewrite, PacketMessage, RewriteInterests};
use crate::error::ParserError;
use crate::proto::{CSvcMsgCreateStringTable, CSvcMsgUpdateStringTable, Message, SvcMessages};
use crate::stream::copy::{bit_position, copy_original_bits};
use crate::stream::reader::{BitsReader, MessageReader, SliceReader};
use crate::stream::writer::{BitsWriter, BitstreamWriter};
use std::io::{Seek, Write};

pub(crate) enum PacketDataRewrite {
    Unchanged,
    Changed(Vec<u8>),
}

// Only edits need storage. Consecutive untouched messages are copied as one bit range.
struct PacketEdit {
    start: usize,
    end: usize,
    replacement: Option<PacketMessage>,
}

impl<'a, R, W> DemoWriter<'a, R, W>
where
    R: BitsReader + MessageReader,
    W: Write + Seek,
{
    pub(crate) fn rewrite_packet_data_if_changed(
        &mut self,
        tick: u32,
        data: &[u8],
        process_state: bool,
    ) -> Result<PacketDataRewrite, ParserError> {
        let mut reader = SliceReader::new(data);
        let retain_messages = self.has_rewriters(RewriteInterests::PACKET_MESSAGES);
        let mut messages = Vec::new();
        let mut edits = Vec::new();
        let mut scratch = std::mem::take(&mut self.packet_scratch);
        let mut message_end = 0;

        'messages: loop {
            let message_start = bit_position(&reader);
            let Some(msg_type) = reader.read_packet_message_into(&mut scratch)? else {
                break;
            };
            let msg_type = msg_type as i32;
            let mut msg_payload = std::mem::take(&mut scratch);
            message_end = bit_position(&reader);

            let mut drop_message = |payload| {
                if !retain_messages {
                    edits.push(PacketEdit {
                        start: message_start,
                        end: message_end,
                        replacement: None,
                    });
                }
                scratch = payload;
            };
            let mut payload_changed = false;
            let ctx = &self.parser.context;
            for mut rewriter in self.rewriters.subscribers(RewriteInterests::PACKET_MESSAGE) {
                match rewriter.rewrite_packet_message(
                    ctx,
                    tick,
                    msg_type,
                    msg_payload.as_slice(),
                )? {
                    MessageRewrite::Drop => {
                        drop_message(msg_payload);
                        continue 'messages;
                    }
                    MessageRewrite::Replace(bytes) => {
                        payload_changed = true;
                        msg_payload = bytes;
                    }
                    MessageRewrite::Keep | MessageRewrite::Rewrite => {}
                }
            }

            let mut handled_entity = false;
            let mut processed_state = false;
            if self.needs_svc_packet_scan() {
                let needs_string_table_context = self.needs_string_table_context();
                let update_string_table_state = process_state && needs_string_table_context;

                if let Ok(svc_msg) = SvcMessages::try_from(msg_type) {
                    match svc_msg {
                        SvcMessages::SvcPacketEntities if self.rewrites_entity_fields() => {
                            if let Some(rewritten) =
                                self.rewrite_svc_packet_entities(msg_payload.as_slice())?
                            {
                                msg_payload = rewritten;
                                payload_changed = true;
                            }
                            handled_entity = true;
                        }
                        SvcMessages::SvcCreateStringTable
                            if needs_string_table_context
                                || self
                                    .has_rewriters(RewriteInterests::SVC_CREATE_STRING_TABLE) =>
                        {
                            let mut msg = CSvcMsgCreateStringTable::decode(msg_payload.as_slice())?;
                            let mut table_changed =
                                self.rewrite_create_string_table_entries(tick, &mut msg)?;
                            for mut rewriter in self
                                .rewriters
                                .subscribers(RewriteInterests::SVC_CREATE_STRING_TABLE)
                            {
                                let ctx = &self.parser.context;
                                match rewriter
                                    .rewrite_svc_create_string_table(ctx, tick, &mut msg)?
                                {
                                    MessageRewrite::Drop => {
                                        drop_message(msg_payload);
                                        continue 'messages;
                                    }
                                    MessageRewrite::Keep => {}
                                    MessageRewrite::Rewrite => {
                                        payload_changed = true;
                                        table_changed = false;
                                        msg_payload = msg.encode_to_vec();
                                    }
                                    MessageRewrite::Replace(bytes) => {
                                        payload_changed = true;
                                        table_changed = false;
                                        if update_string_table_state {
                                            msg =
                                                CSvcMsgCreateStringTable::decode(bytes.as_slice())?;
                                        }
                                        msg_payload = bytes;
                                    }
                                }
                            }
                            if update_string_table_state {
                                self.process_create_string_table(&msg)?;
                                processed_state = true;
                            }
                            if table_changed {
                                msg_payload = msg.encode_to_vec();
                                payload_changed = true;
                            }
                        }
                        SvcMessages::SvcUpdateStringTable
                            if needs_string_table_context
                                || self
                                    .has_rewriters(RewriteInterests::SVC_UPDATE_STRING_TABLE) =>
                        {
                            let mut msg = CSvcMsgUpdateStringTable::decode(msg_payload.as_slice())?;
                            let mut table_changed =
                                self.rewrite_update_string_table_entries(tick, &mut msg)?;
                            for mut rewriter in self
                                .rewriters
                                .subscribers(RewriteInterests::SVC_UPDATE_STRING_TABLE)
                            {
                                let ctx = &self.parser.context;
                                match rewriter
                                    .rewrite_svc_update_string_table(ctx, tick, &mut msg)?
                                {
                                    MessageRewrite::Drop => {
                                        drop_message(msg_payload);
                                        continue 'messages;
                                    }
                                    MessageRewrite::Keep => {}
                                    MessageRewrite::Rewrite => {
                                        payload_changed = true;
                                        table_changed = false;
                                        msg_payload = msg.encode_to_vec();
                                    }
                                    MessageRewrite::Replace(bytes) => {
                                        payload_changed = true;
                                        table_changed = false;
                                        if update_string_table_state {
                                            msg =
                                                CSvcMsgUpdateStringTable::decode(bytes.as_slice())?;
                                        }
                                        msg_payload = bytes;
                                    }
                                }
                            }
                            if update_string_table_state {
                                self.process_update_string_table(&msg)?;
                                processed_state = true;
                            }
                            if table_changed {
                                msg_payload = msg.encode_to_vec();
                                payload_changed = true;
                            }
                        }
                        _ => {}
                    }
                }
            }

            if process_state && !handled_entity && !processed_state {
                self.process_packet_message_state(msg_type, msg_payload.as_slice())?;
            }

            if retain_messages {
                messages.push(PacketMessage::new(msg_type, msg_payload));
            } else if payload_changed {
                edits.push(PacketEdit {
                    start: message_start,
                    end: message_end,
                    replacement: Some(PacketMessage::new(msg_type, msg_payload)),
                });
            } else {
                scratch = msg_payload;
            }
        }
        self.packet_scratch = scratch;

        for mut rewriter in self
            .rewriters
            .subscribers(RewriteInterests::PACKET_MESSAGES)
        {
            let ctx = &self.parser.context;
            rewriter.rewrite_packet_messages(ctx, tick, &mut messages)?;
        }

        if !retain_messages && edits.is_empty() {
            return Ok(PacketDataRewrite::Unchanged);
        }

        let mut out = Vec::with_capacity(data.len());
        let mut writer = BitstreamWriter::new(&mut out);
        if retain_messages {
            for message in messages {
                writer.write_ubit_var(message.msg_type as u32)?;
                writer.write_var_u32(message.payload.len() as u32)?;
                writer.write_bytes(message.payload.as_slice())?;
            }
        } else {
            let mut start = 0;
            for edit in edits {
                copy_original_bits(data, start, edit.start - start, &mut writer)?;
                if let Some(message) = edit.replacement {
                    writer.write_ubit_var(message.msg_type as u32)?;
                    writer.write_var_u32(message.payload.len() as u32)?;
                    writer.write_bytes(&message.payload)?;
                }
                start = edit.end;
            }
            copy_original_bits(data, start, message_end - start, &mut writer)?;
        }
        writer.flush()?;
        drop(writer);
        Ok(PacketDataRewrite::Changed(out))
    }
}
