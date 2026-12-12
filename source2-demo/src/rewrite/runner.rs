use super::{DemoWriter, MessageRewrite, RawDemoMessage, RewriteInterests};
use crate::error::ParserError;
use crate::stream::reader::{read_raw_command, MessageReader};
use std::io::{Seek, Write};

pub(crate) enum DemoMessageRewrite {
    Keep(Option<Vec<u8>>),
    Drop,
}

impl<'a, R, W> DemoWriter<'a, R, W>
where
    R: MessageReader,
    W: Write + Seek,
{
    /// Parses the demo while writing the rewritten stream.
    pub fn run(&mut self) -> Result<(), ParserError> {
        self.parser.reader.seek_command(0)?;
        let mut header = Vec::new();
        self.parser.reader.read_frame_into(16, &mut header)?;
        self.writer.write_all(&header)?;
        self.bytes_written = header.len() as u64;

        let mut buffer = Vec::new();
        while let Some(message) = read_raw_command(&mut self.parser.reader, buffer)? {
            self.update_context_tick(message.tick);

            if let DemoMessageRewrite::Keep(payload) = self.rewrite_demo_message(&message)? {
                self.write_demo_command(&message, payload)?;
            }
            buffer = message.raw_payload;
        }

        self.finalize_header_offsets()?;
        Ok(())
    }

    fn rewrite_demo_message(
        &mut self,
        message: &RawDemoMessage,
    ) -> Result<DemoMessageRewrite, ParserError> {
        let mut payload = None;
        if self.has_rewriters(RewriteInterests::DEMO_MESSAGE) {
            let original = message.payload()?;
            let ctx = &self.parser.context;
            for mut rewriter in self.rewriters.subscribers(RewriteInterests::DEMO_MESSAGE) {
                match rewriter.rewrite_demo_message(
                    ctx,
                    message.tick,
                    message.msg_type,
                    payload.as_deref().unwrap_or(original),
                )? {
                    MessageRewrite::Drop => return Ok(DemoMessageRewrite::Drop),
                    MessageRewrite::Replace(bytes) => {
                        payload = Some(bytes);
                    }
                    MessageRewrite::Keep | MessageRewrite::Rewrite => {}
                }
            }
        }

        Ok(DemoMessageRewrite::Keep(payload))
    }

    fn update_context_tick(&mut self, tick: u32) {
        self.parser.context.previous_tick = self.parser.context.tick;
        self.parser.context.tick = tick;
    }
}
