//! Demo runner implementations for parser execution.
//!
//! This module provides the [`DemoRunner`] trait which defines methods for
//! controlling replay parsing execution.

use crate::error::ParserError;
use crate::parser::messages::DemoMessages;
use crate::parser::DemoCommands;
use crate::parser::Parser;
use crate::proto::*;
use crate::stream::reader::{MessageReader, OuterMessage};
use crate::Entity;
use std::cmp::min;
use std::mem;

/// Trait for controlling replay parsing execution.
///
/// Provides methods to run the parser to completion, to a specific tick,
/// or to jump to a tick without full processing.
pub trait DemoRunner {
    /// Processes the entire replay from start to finish.
    ///
    /// This method processes all demo commands sequentially, calling registered
    /// observers for each event. The final packet is [`CDemoFileInfo`].
    ///
    /// # Errors
    ///
    /// Returns [`ParserError`] if parsing fails.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use source2_demo::prelude::*;
    ///
    /// # fn main() -> anyhow::Result<()> {
    /// let replay = std::fs::read("replay.dem")?;
    /// let mut parser = Parser::new(&replay)?;
    /// parser.register_observer::<MyObserver>();
    /// parser.run_to_end()?;
    /// # Ok(())
    /// # }
    /// # #[derive(Default)]
    /// # struct MyObserver;
    /// # impl Observer for MyObserver {}
    /// ```
    fn run_to_end(&mut self) -> Result<(), ParserError>;

    /// Processes the replay up to a specific tick.
    ///
    /// Stops parsing when every command at the specified tick has been
    /// processed. All observers are called for events up to and including
    /// that tick. The reader is left at the first command of the next tick.
    ///
    /// # Arguments
    ///
    /// * `target_tick` - The tick to parse up to (inclusive)
    ///
    /// # Errors
    ///
    /// Returns [`ParserError`] if parsing fails.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use source2_demo::prelude::*;
    ///
    /// # fn main() -> anyhow::Result<()> {
    /// let replay = std::fs::File::open("replay.dem")?;
    /// let mut parser = Parser::from_reader(&replay)?;
    ///
    /// // Process first 5 minutes (30 ticks per second * 60 seconds * 5 minutes)
    /// parser.run_to_tick(9000)?;
    /// # Ok(())
    /// # }
    /// ```
    fn run_to_tick(&mut self, target_tick: u32) -> Result<(), ParserError>;

    /// Jumps to a specific tick without full processing.
    ///
    /// This is an optimized method that seeks to the target tick without
    /// calling observers for intermediate events. Useful for jumping to
    /// a specific point in a replay quickly.
    ///
    /// After jumping, you can continue parsing normally with observers active.
    ///
    /// # Arguments
    ///
    /// * `target_tick` - The tick to jump to
    ///
    /// # Errors
    ///
    /// Returns [`ParserError`] if seeking fails.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use source2_demo::prelude::*;
    ///
    /// # fn main() -> anyhow::Result<()> {
    /// let replay = std::fs::File::open("replay.dem")?;
    /// let mut parser = Parser::from_reader(&replay)?;
    ///
    /// // Jump to 10 minutes in
    /// parser.jump_to_tick(18000)?;
    ///
    /// // Now register observers and continue
    /// parser.register_observer::<MyObserver>();
    /// parser.run_to_tick(20000)?;
    /// # Ok(())
    /// # }
    /// # #[derive(Default)]
    /// # struct MyObserver;
    /// # impl Observer for MyObserver {}
    /// ```
    fn jump_to_tick(&mut self, target_tick: u32) -> Result<(), ParserError>;
}

impl<'a, R> DemoRunner for Parser<'a, R>
where
    R: MessageReader,
{
    fn run_to_end(&mut self) -> Result<(), ParserError> {
        self.prologue()?;

        let mut message = OuterMessage::default();
        while self.reader.read_next_into(&mut message)? {
            self.on_tick_start(message.tick)?;
            self.on_demo_command(message.msg_type, message.buf.as_slice())?;
        }
        self.finish_tick()?;

        Ok(())
    }

    fn run_to_tick(&mut self, target_tick: u32) -> Result<(), ParserError> {
        assert!(target_tick > self.context.tick || self.context.tick == u32::MAX);

        self.prologue()?;

        let target_tick = min(target_tick, self.last_tick);

        let mut message = OuterMessage::default();
        loop {
            let position = self.reader.command_position();
            if !self.reader.read_next_into(&mut message)? {
                self.finish_tick()?;
                break;
            }
            if message.tick > target_tick {
                self.reader.seek_command(position)?;
                self.finish_tick()?;
                break;
            }
            self.on_tick_start(message.tick)?;
            self.on_demo_command(message.msg_type, message.buf.as_slice())?;
        }

        Ok(())
    }

    fn jump_to_tick(&mut self, target_tick: u32) -> Result<(), ParserError> {
        let target_tick = min(target_tick, self.last_tick);

        if target_tick == self.context.tick {
            return Ok(());
        }

        // Observers are removed for the jump, but their interests stay set.
        // Drop anything already queued so it cannot be dispatched later.
        #[cfg(feature = "dota")]
        self.combat_log.clear();
        #[cfg(feature = "deadlock")]
        self.citadel_combat_log.clear();

        self.seeking = true;
        let result = self.jump_without_observers(target_tick);
        self.seeking = false;
        result
    }
}

impl<'a, R> Parser<'a, R>
where
    R: MessageReader,
{
    fn jump_without_observers(&mut self, target_tick: u32) -> Result<(), ParserError> {
        if self.context.tick != u32::MAX && target_tick < self.context.tick {
            self.context.last_full_packet_tick = u32::MAX;
            self.context.tick = u32::MAX;
            self.context.net_tick = u32::MAX;
            self.tick_finalized = false;
            self.reader.seek_command(16)?;

            self.context.entities.entities_vec = vec![Entity::default(); 8192];

            self.context.string_tables.tables.clear();
            self.context.string_tables.name_to_table.clear();
            self.context.game_events.list.clear();
            self.read_prologue()?;
        } else {
            self.prologue()?;
        }

        let observers = mem::take(&mut self.observers);
        let result = self.seek_to_tick(target_tick);
        self.skip_deltas = false;
        self.observers = observers;
        result
    }
}

impl<R: MessageReader> Parser<'_, R> {
    /// Emits `on_tick_end` once for the current tick. A tick that was never
    /// started (`u32::MAX`) and a tick that already ended are left alone.
    pub(crate) fn finish_tick(&mut self) -> Result<(), ParserError> {
        if self.tick_finalized || self.context.tick == u32::MAX {
            return Ok(());
        }
        self.tick_finalized = true;
        self.on_tick_end()
    }

    fn seek_to_tick(&mut self, target_tick: u32) -> Result<(), ParserError> {
        if target_tick == 0 {
            self.context.tick = 0;
            self.context.previous_tick = 0;
            let mut message = OuterMessage::default();
            loop {
                let position = self.reader.command_position();
                if !self.reader.read_next_into(&mut message)? {
                    break;
                }
                if (message.tick as i32) > 0 {
                    self.reader.seek_command(position)?;
                    break;
                }
                self.on_demo_command(message.msg_type, message.buf.as_slice())?;
            }
            self.tick_finalized = true;
            return Ok(());
        }

        // A regular packet can precede a full packet at the same tick.
        // Replay that tick in command order, just as run_to_tick does.
        let mut packets = self.full_packets.before(&mut self.reader, target_tick)?;
        self.skip_deltas = !packets.is_empty();
        let mut message = OuterMessage::default();
        loop {
            if let Some(index) = packets.next() {
                self.reader.seek_command(self.full_packets.offset(index))?;
            }
            let position = self.reader.command_position();
            if !self.reader.read_next_into(&mut message)? {
                break;
            }
            if message.tick > target_tick {
                self.reader.seek_command(position)?;
                break;
            }
            self.context.previous_tick = self.context.tick;
            self.context.tick = message.tick;

            if self.skip_deltas
                && self.context.last_full_packet_tick != u32::MAX
                && !packets.is_empty()
            {
                if let Some(tables) = CDemoFullPacket::decode(message.buf.as_slice())?.string_table
                {
                    self.dem_string_tables(tables)?;
                }
                continue;
            }

            self.on_demo_command(message.msg_type, message.buf.as_slice())?;
            self.skip_deltas = !packets.is_empty();
        }

        self.tick_finalized = true;
        Ok(())
    }
}
