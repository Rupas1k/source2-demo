//! Apply demo commands to replay state and notify observers.
//! Rewriting reuses these handlers through the internal DemoCommands trait.

mod commands;
mod context;
mod messages;
mod observer;
mod runner;
mod svc;

pub use context::*;
pub use observer::*;
pub use runner::DemoRunner;

use crate::error::*;
use crate::proto::*;
use crate::stream::reader::{
    packet_payload, FieldReader, FullPacketIndex, MessageReader, OuterMessage, SeekableReader,
    SliceReader,
};
use std::cell::RefCell;
use std::rc::Rc;

use crate::try_observers;
pub(crate) use commands::DemoCommands;
use messages::DemoMessages;
#[cfg(any(feature = "dota", feature = "deadlock"))]
use std::collections::VecDeque;

#[cfg(feature = "entity-field-updates")]
pub(crate) struct FieldUpdateRecipient {
    observer: usize,
    names: Option<fn(&str, &str) -> bool>,
    paths: Option<fn(&crate::Class, &crate::entity::field::FieldPath) -> bool>,
}

#[cfg(feature = "entity-field-selection")]
pub(crate) struct FieldSelection {
    pub(crate) roots: Option<fn(&str, &str, bool) -> bool>,
    pub(crate) sets: &'static [crate::__paths::TrackedFields],
}

/// Main parser for Source 2 demo files.
///
/// The parser maintains the replay state and processes demo commands
/// sequentially. It supports multiple observers that can react to different
/// types of events.
///
/// # Examples
///
/// ## Basic usage with chat messages
///
/// ```ignore
/// use source2_demo::prelude::*;
///
/// #[derive(Default)]
/// struct ChatLogger;
///
/// #[observer]
/// impl ChatLogger {
///     #[on_message]
///     fn on_chat(&mut self, ctx: &Context, msg: CDotaUserMsgChatMessage) -> ObserverResult {
///         println!("{}", msg.message_text());
///         Ok(())
///     }
/// }
///
/// fn main() -> anyhow::Result<()> {
///     let replay = std::fs::File::open("replay.dem")?;
///
///     let mut parser = Parser::from_reader(&replay)?;
///     parser.register_observer::<ChatLogger>();
///     parser.run_to_end()?;
///
///     Ok(())
/// }
/// ```
///
/// ## Processing entities
///
/// ```no_run
/// use source2_demo::prelude::*;
///
/// #[derive(Default)]
/// struct HeroTracker;
///
/// impl Observer for HeroTracker {
///     fn interests(&self) -> Interests {
///         Interests::ENTITY_STATE | Interests::ENTITY_EVENTS
///     }
///
///     fn on_entity(
///         &mut self,
///         ctx: &Context,
///         event: EntityEvents,
///         entity: &Entity,
///     ) -> ObserverResult {
///         if entity.class().name().starts_with("CDOTA_Unit_Hero_") {
///             let health: i32 = property!(entity, "m_iHealth");
///             println!("Hero {} health: {}", entity.class().name(), health);
///         }
///         Ok(())
///     }
/// }
/// # fn main() {}
/// ```
pub struct Parser<'a, R = SliceReader<'a>>
where
    R: MessageReader,
{
    pub(crate) reader: R,
    pub(crate) field_reader: FieldReader,
    packet_buffer: Vec<u8>,
    #[cfg(feature = "entity-field-selection")]
    field_selection: Vec<FieldSelection>,

    pub(crate) observers: Vec<Box<dyn Observer + 'a>>,
    pub(crate) observer_masks: Vec<Interests>,
    pub(crate) global_mask: Interests,
    #[cfg(feature = "entity-field-updates")]
    pub(crate) field_recipients: Vec<FieldUpdateRecipient>,
    #[cfg(feature = "entity-field-updates")]
    field_updates: Vec<crate::metadata::EntityFieldUpdate>,

    #[cfg(feature = "dota")]
    pub(crate) combat_log: VecDeque<CMsgDotaCombatLogEntry>,
    #[cfg(feature = "deadlock")]
    pub(crate) citadel_combat_log: VecDeque<CMsgCitadelCombatLogEntry>,

    pub(crate) prologue_completed: bool,
    pub(crate) skip_deltas: bool,
    /// The current tick's `on_tick_end` has already run. The next tick start
    /// must not emit it again.
    tick_finalized: bool,
    /// `jump_to_tick` is applying commands without observers. Combat logs from
    /// those commands must not be queued for a later tick.
    seeking: bool,
    full_packets: FullPacketIndex,

    pub(crate) last_tick: u32,
    pub(crate) context: Context,

    _phantom: std::marker::PhantomData<&'a ()>,
}

impl<'a> Parser<'a, SliceReader<'a>> {
    /// Creates a new parser instance from replay bytes.
    ///
    /// This method validates the replay file format and reads the file header.
    /// The replay data should remain valid for the lifetime of the parser.
    ///
    /// # Arguments
    ///
    /// * `replay` - Byte slice containing the demo file data (typically
    ///   memory-mapped)
    ///
    /// # Errors
    ///
    /// Returns [`ParserError::WrongMagic`] if the file is not a valid Source 2
    /// demo file. Returns [`ParserError::ReplayEncodingError`] if the file
    /// header is corrupted.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use source2_demo::prelude::*;
    /// use std::fs::File;
    ///
    /// # fn main() -> anyhow::Result<()> {
    /// // Using memory-mapped file (recommended for large files)
    /// let file = File::open("replay.dem")?;
    /// let replay = unsafe { memmap2::Mmap::map(&file)? };
    /// let parser = Parser::new(&replay)?;
    ///
    /// // Or read into memory (for small files)
    /// let replay = std::fs::read("replay.dem")?;
    /// let parser = Parser::new(&replay)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn new(replay: &'a [u8]) -> Result<Self, ParserError> {
        if replay.len() < 16 {
            return Err(ParserError::WrongMagic);
        }
        Self::from_stream(SliceReader::new(replay))
    }

    /// Creates a new parser from replay bytes (same as `new`).
    ///
    /// This is an alias for [`Parser::new`] that makes it explicit if you're
    /// using a slice.
    ///
    /// # Arguments
    ///
    /// * `replay` - Byte slice containing the demo file data
    ///
    /// # Errors
    ///
    /// Returns [`ParserError::WrongMagic`] if the file is not a valid Source 2
    /// demo file.
    #[inline]
    pub fn from_slice(replay: &'a [u8]) -> Result<Self, ParserError> {
        Self::new(replay)
    }
}

impl<S> Parser<'static, SeekableReader<S>>
where
    S: std::io::Read + std::io::Seek,
{
    /// Byte offset immediately after the last command read by this parser.
    pub fn replay_position(&self) -> usize {
        self.reader.command_position()
    }

    /// Creates a new parser from a reader.
    ///
    /// Uses SeekableReader for reading data from the reader, but internally
    /// uses SliceReader for parsing message buffers for maximum
    /// performance.
    ///
    /// # Arguments
    ///
    /// * `reader` - Any type implementing Read + Seek (e.g., File, Cursor,
    ///   BufReader)
    ///
    /// # Errors
    ///
    /// Returns an error if reading from the reader fails or data is invalid.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use source2_demo::prelude::*;
    /// use std::fs::File;
    ///
    /// # fn main() -> anyhow::Result<()> {
    /// let file = File::open("replay.dem")?;
    /// let mut parser = Parser::from_reader(file)?;
    /// parser.run_to_end()?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn from_reader(reader: S) -> Result<Self, ParserError> {
        Self::from_stream(SeekableReader::new(reader)?)
    }
}

impl<'a, R> Parser<'a, R>
where
    R: MessageReader,
{
    fn from_stream(mut reader: R) -> Result<Self, ParserError> {
        let mut header = Vec::new();
        reader.read_frame_into(16, &mut header)?;
        if !header.starts_with(b"PBDEMS2\0") {
            return Err(ParserError::WrongMagic);
        }
        let offset = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
        reader.seek_command(offset)?;
        let info = reader
            .read_next_message()?
            .ok_or(ParserError::ReplayEncodingError)?;
        let replay_info = CDemoFileInfo::decode(info.buf.as_slice())?;
        let last_tick = replay_info.playback_ticks() as u32;

        reader.seek_command(16)?;

        Ok(Parser {
            reader,
            field_reader: FieldReader::default(),
            packet_buffer: Vec::new(),
            #[cfg(feature = "entity-field-selection")]
            field_selection: Vec::new(),

            observers: Vec::default(),
            observer_masks: Vec::default(),
            #[cfg(feature = "entity-field-updates")]
            field_recipients: Vec::new(),
            #[cfg(feature = "entity-field-updates")]
            field_updates: Vec::new(),
            global_mask: Interests::empty(),

            #[cfg(feature = "dota")]
            combat_log: VecDeque::default(),
            #[cfg(feature = "deadlock")]
            citadel_combat_log: VecDeque::default(),

            prologue_completed: false,
            skip_deltas: false,
            tick_finalized: false,
            seeking: false,
            full_packets: FullPacketIndex::default(),

            context: Context::new(replay_info),
            last_tick,
            _phantom: std::marker::PhantomData,
        })
    }

    /// Returns a reference to the current parser context.
    ///
    /// The context contains the current state of the replay, including
    /// - Entities and their properties
    /// - String tables
    /// - Game events
    /// - Current tick and game build
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use source2_demo::prelude::*;
    ///
    /// # fn main() -> anyhow::Result<()> {
    /// # let replay = std::fs::File::open("replay.dem")?;
    /// let parser = Parser::from_reader(&replay)?;
    /// let ctx = parser.context();
    /// println!("Current tick: {}", ctx.tick());
    /// println!("Game build: {}", ctx.game_build());
    /// # Ok(())
    /// # }
    /// ```
    pub fn context(&self) -> &Context {
        &self.context
    }

    /// Returns replay file information.
    /// Contains metadata about the replay including:
    /// - Playback duration
    /// - Server information
    /// - Game-specific details
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use source2_demo::prelude::*;
    ///
    /// # fn main() -> anyhow::Result<()> {
    /// # let replay = std::fs::File::open("replay.dem")?;
    /// let parser = Parser::from_reader(&replay)?;
    /// let info = parser.replay_info();
    /// println!("Playback ticks: {}", info.playback_ticks());
    /// # Ok(())
    /// # }
    /// ```
    pub fn replay_info(&self) -> &CDemoFileInfo {
        self.context.replay_info()
    }

    /// Registers an observer and returns a reference-counted handle to it.
    ///
    /// Observers must implement the [`Observer`] trait and [`Default`].
    /// Use the `#[observer]` attribute macro to automatically implement the
    /// trait.
    ///
    /// The returned `Rc<RefCell<T>>` allows you to access the observer's state
    /// after parsing completes.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Observer type that implements [`Observer`] and [`Default`]
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use source2_demo::prelude::*;
    /// use std::cell::RefCell;
    /// use std::rc::Rc;
    ///
    /// #[derive(Default)]
    /// struct Stats {
    ///     message_count: usize,
    /// }
    ///
    /// #[observer]
    /// impl Stats {
    ///     #[on_message]
    ///     fn on_chat(&mut self, ctx: &Context, msg: CDotaUserMsgChatMessage) -> ObserverResult {
    ///         self.message_count += 1;
    ///         Ok(())
    ///     }
    /// }
    ///
    /// # fn main() -> anyhow::Result<()> {
    /// # let replay = std::fs::File::open("replay.dem")?;
    /// let mut parser = Parser::from_reader(&replay)?;
    /// let stats = parser.register_observer::<Stats>();
    /// parser.run_to_end()?;
    ///
    /// println!("Total messages: {}", stats.borrow().message_count);
    /// # Ok(())
    /// # }
    /// ```
    pub fn register_observer<T>(&mut self) -> Rc<RefCell<T>>
    where
        T: Observer + Default + 'a,
    {
        self.add_observer(T::default())
    }

    /// Adds an already constructed observer and returns a handle to its state.
    ///
    /// Use this when the observer needs custom constructor state. Observers run
    /// in registration order.
    ///
    /// # Panics
    /// The first observer that reads entity state must be registered before
    /// parsing begins. Register it before [`run_to_tick`](crate::DemoRunner::run_to_tick),
    /// [`run_to_end`](crate::DemoRunner::run_to_end), or
    /// [`jump_to_tick`](crate::DemoRunner::jump_to_tick). Entity packets are
    /// skipped until something asks for them, so that observer cannot rebuild
    /// state that was never decoded. A later entity observer is accepted while
    /// entity state is already being decoded. Observers that do not read
    /// entities can be added at any time. Adding an entity observer after
    /// classes have loaded with selective tracking also panics.
    pub fn add_observer<T>(&mut self, observer: T) -> Rc<RefCell<T>>
    where
        T: Observer + 'a,
    {
        let rc = Rc::new(RefCell::new(observer));
        let mask = rc.borrow().interests();
        if mask.contains(Interests::ENTITY_STATE) && self.prologue_completed {
            assert!(
                self.global_mask.contains(Interests::ENTITY_STATE),
                "register entity observers before parsing begins"
            );
        }
        #[cfg(feature = "entity-field-selection")]
        if mask.contains(Interests::ENTITY_STATE) {
            let first = !self.global_mask.contains(Interests::ENTITY_STATE);
            let observer = rc.borrow();
            self.register_field_selection(
                first,
                FieldSelection {
                    roots: observer.field_tracking_filter(),
                    sets: observer.tracked_field_sets(),
                },
            );
        }
        self.global_mask |= mask;
        self.observer_masks.push(mask);
        self.observers.push(Box::new(rc.clone()));
        rc
    }

    #[cfg(feature = "entity-field-selection")]
    pub(crate) fn register_field_selection(&mut self, first: bool, selection: FieldSelection) {
        if !self.context.classes.classes_vec.is_empty() {
            assert!(
                self.field_selection.is_empty(),
                "register entity handlers before selective parsing"
            );
        } else if first || !self.field_selection.is_empty() {
            // An empty selection after the first handler means full state.
            if selection.roots.is_none() && selection.sets.is_empty() {
                self.field_selection.clear();
            } else {
                self.field_selection.push(selection);
            }
        }
    }

    #[inline]
    pub(crate) fn selects_fields(&self) -> bool {
        #[cfg(feature = "entity-field-selection")]
        {
            !self.field_selection.is_empty()
        }
        #[cfg(not(feature = "entity-field-selection"))]
        {
            false
        }
    }

    #[inline]
    fn anyone_interested(&self, flag: Interests) -> bool {
        self.global_mask.intersects(flag)
    }

    pub(crate) fn prologue(&mut self) -> Result<(), ParserError> {
        if self.prologue_completed {
            return Ok(());
        }
        self.read_prologue()
    }

    fn read_prologue(&mut self) -> Result<(), ParserError> {
        let mut message = OuterMessage::default();
        while self.reader.read_next_into(&mut message)? {
            if self.prologue_completed
                && (message.msg_type == EDemoCommands::DemSendTables
                    || message.msg_type == EDemoCommands::DemClassInfo)
            {
                continue;
            }

            self.on_demo_command(message.msg_type, message.buf.as_slice())?;

            if message.msg_type == EDemoCommands::DemSyncTick {
                self.prologue_completed = true;
                break;
            }
        }

        Ok(())
    }

    pub(crate) fn on_demo_command(
        &mut self,
        msg_type: EDemoCommands,
        msg: &[u8],
    ) -> Result<(), ParserError> {
        match msg_type {
            EDemoCommands::DemSendTables => {
                self.dem_send_tables(CDemoSendTables::decode(msg)?)?;
            }
            EDemoCommands::DemClassInfo => {
                self.dem_class_info(CDemoClassInfo::decode(msg)?)?;
            }
            EDemoCommands::DemPacket | EDemoCommands::DemSignonPacket => {
                self.dem_packet(&packet_payload(msg)?)?;
            }
            EDemoCommands::DemFullPacket => self.dem_full_packet(msg)?,
            EDemoCommands::DemStringTables => {
                self.dem_string_tables(CDemoStringTables::decode(msg)?)?
            }
            EDemoCommands::DemStop => {
                self.dem_stop()?;
            }
            _ => {}
        };

        try_observers!(
            self,
            DEMO_MESSAGE,
            on_demo_command(&self.context, msg_type, msg)
        )?;
        Ok(())
    }
}

impl<S> Parser<'static, SeekableReader<S>>
where
    S: std::io::Read + std::io::Seek,
{
    /// Extracts match details from a Deadlock replay.
    ///
    /// This method scans through the replay to find and extract post-match
    /// details specific to Deadlock games. It searches for the
    /// `KEUserMsgPostMatchDetails` message and returns the decoded match
    /// metadata.
    ///
    /// # Errors
    ///
    /// Returns `ParserError::MatchDetailsNotFound` if the match details message
    /// cannot be found in the replay.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use source2_demo::prelude::*;
    ///
    /// # fn main() -> anyhow::Result<()> {
    /// let replay = std::fs::File::open("deadlock_replay.dem")?;
    /// let mut parser = Parser::from_reader(&replay)?;
    /// let match_details = parser.deadlock_match_details()?;
    /// println!("Match info available: {}", match_details.match_info.is_some());
    ///
    /// Ok(())
    /// }
    /// ```
    #[cfg(feature = "deadlock")]
    pub fn deadlock_match_details(&mut self) -> Result<CMsgMatchMetaDataContents, ParserError> {
        self.reader.read_deadlock_match_details()
    }
}

impl<'a> Parser<'a, SliceReader<'a>> {
    /// Extracts match details from a Deadlock replay.
    ///
    /// This method scans through the replay to find and extract post-match
    /// details specific to Deadlock games. It searches for the
    /// `KEUserMsgPostMatchDetails` message and returns the decoded match
    /// metadata.
    ///
    /// # Errors
    ///
    /// Returns `ParserError::MatchDetailsNotFound` if the match details message
    /// cannot be found in the replay.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use source2_demo::prelude::*;
    ///
    /// # fn main() -> anyhow::Result<()> {
    /// let replay = std::fs::read("deadlock_replay.dem")?;
    /// let mut parser = Parser::new(&replay)?;
    /// let match_details = parser.deadlock_match_details()?;
    /// println!("Match info available: {}", match_details.match_info.is_some());
    ///
    /// Ok(())
    /// }
    /// ```
    #[cfg(feature = "deadlock")]
    pub fn deadlock_match_details(&mut self) -> Result<CMsgMatchMetaDataContents, ParserError> {
        self.reader.read_deadlock_match_details()
    }
}
