//! Coordinate rewrite callbacks and output using a Parser for replay state.
//! Keep original command bytes available for unchanged output.

mod baseline;
mod commands;
mod entity;
mod output;
pub(crate) mod packet;
mod packet_state;
mod registry;
mod rewriter;
mod runner;
mod string_table;

use crate::entity::field::{FieldPath, FieldValue, Serializer};
use crate::entity::{Entity, EntityEvents};
use crate::error::ParserError;
use crate::parser::Parser;
use crate::stream::reader::{FieldPathCodec, MessageReader, SeekableReader, SliceReader};
use crate::string_table::PackedStringTableState;
use std::cell::RefCell;
use std::io::{Seek, Write};
use std::rc::Rc;

pub(crate) use crate::stream::reader::RawDemoMessage;
pub use rewriter::{
    rewrite_protobuf_message, DemoRewriter, MessageRewrite, PacketMessage, RewriteInterests,
};

const INSTANCE_BASELINE_TABLE: &str = "instancebaseline";

struct FieldReplacement {
    length_index: usize,
    serializer: Rc<Serializer>,
    fp: FieldPath,
    value: FieldValue,
    value_start: usize,
    value_end: usize,
}

struct DecodedEntityField {
    fp: FieldPath,
    container: bool,
    name: Rc<str>,
    value_start: usize,
    value_end: usize,
}

struct FieldRewriteFilter {
    matches: fn(&str, Option<&str>) -> bool,
    paths: Option<fn(&crate::Class, &FieldPath) -> bool>,
    uses_name: bool,
    standalone: bool,
    enabled: bool,
}

struct EntityRewriteState {
    filters: Vec<FieldRewriteFilter>,
    filter_cache: crate::HashMap<i32, entity::ClassFilterCache>,
    field_path_codec: FieldPathCodec,
    rewrite_paths: Vec<FieldPath>,
    decoded_fields: Vec<DecodedEntityField>,
    length_index: usize,
    replacements: Vec<FieldReplacement>,
}

impl EntityRewriteState {
    fn new() -> Self {
        Self {
            filters: Vec::new(),
            filter_cache: Default::default(),
            field_path_codec: FieldPathCodec::default(),
            rewrite_paths: Vec::new(),
            decoded_fields: Vec::new(),
            length_index: 0,
            replacements: Vec::new(),
        }
    }
}

#[derive(Default)]
struct StringTableRewriteState {
    tables: Vec<Option<PackedStringTableState>>,
}

impl StringTableRewriteState {
    fn len(&self) -> usize {
        self.tables.len()
    }

    fn ensure(&mut self, table_id: usize) {
        if self.tables.len() <= table_id {
            self.tables.resize_with(table_id + 1, || None);
        }
    }

    fn set(&mut self, table_id: usize, state: PackedStringTableState) {
        self.tables[table_id] = Some(state);
    }

    fn take(&mut self, table_id: usize) -> Option<PackedStringTableState> {
        self.tables[table_id].take()
    }
}

/// Demo writer that reads demo messages and writes a rewritten stream.
///
/// The writer maintains the parser metadata needed for the registered
/// rewrites, such as serializers, classes, string tables, baselines, and
/// entity state. Output targets must be seekable so the demo header can be
/// patched after writing.
pub struct DemoWriter<'a, R, W>
where
    R: MessageReader,
    W: Write + Seek,
{
    pub(crate) parser: Parser<'a, R>,
    writer: W,
    string_table_rewrite: StringTableRewriteState,
    rewriters: registry::Registry<'a>,
    entity_rewrite: EntityRewriteState,
    encoder: crate::stream::writer::CommandEncoder,
    packet_scratch: Vec<u8>,
    bytes_written: u64,
    file_info_offset: Option<u64>,
    spawn_groups_offset: Option<u64>,
}

impl<'a, R, W> DemoWriter<'a, R, W>
where
    R: MessageReader,
    W: Write + Seek,
{
    /// Creates a new demo writer from an existing parser and output target.
    pub fn new(parser: Parser<'a, R>, writer: W) -> Self {
        Self {
            parser,
            writer,
            string_table_rewrite: StringTableRewriteState::default(),
            rewriters: registry::Registry::new(),
            entity_rewrite: EntityRewriteState::new(),
            encoder: Default::default(),
            packet_scratch: Vec::new(),
            bytes_written: 0,
            file_info_offset: None,
            spawn_groups_offset: None,
        }
    }

    /// Adds an already constructed demo rewriter and returns a handle to it.
    ///
    /// Use this when the rewriter needs custom constructor state. Rewriters run
    /// in registration order; message callbacks see the output of earlier
    /// rewriters.
    pub fn add_rewriter<T>(&mut self, rewriter: T) -> Rc<RefCell<T>>
    where
        T: DemoRewriter + 'a,
    {
        let interests = rewriter.interests();
        if interests.contains(RewriteInterests::ENTITY_FIELDS) {
            #[cfg(feature = "entity-field-selection")]
            self.parser.register_field_selection(
                self.entity_rewrite.filters.is_empty(),
                crate::parser::FieldSelection {
                    roots: rewriter.field_tracking_filter(),
                    sets: rewriter.tracked_field_sets(),
                },
            );
            self.entity_rewrite.filter_cache.clear();
            self.entity_rewrite.filters.push(FieldRewriteFilter {
                matches: rewriter.field_rewrite_filter(),
                paths: rewriter.field_path_filter(),
                uses_name: rewriter.field_rewrite_uses_name(),
                standalone: rewriter.is_entity_filter_only(),
                enabled: false,
            });
        }
        let rewriter = Rc::new(RefCell::new(rewriter));
        self.rewriters.register(rewriter.clone());
        rewriter
    }

    /// Registers a default demo rewriter and returns a handle to it.
    ///
    /// This mirrors
    /// [`Parser::register_observer`](crate::Parser::register_observer): the
    /// writer constructs `T::default()`, registers it, and returns an
    /// `Rc<RefCell<T>>` so callers can inspect accumulated state after
    /// writing.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// # use source2_demo::prelude::*;
    /// # use source2_demo::proto::CDotaUserMsgChatMessage;
    /// # use source2_demo::writer::*;
    /// # use std::fs::File;
    /// #[derive(Default)]
    /// struct RemoveChat;
    ///
    /// #[rewriter]
    /// impl RemoveChat {
    ///     #[rewrite_packet_message]
    ///     fn remove_chat(
    ///         &mut self,
    ///         _message: CDotaUserMsgChatMessage,
    ///     ) -> Result<MessageRewrite, ParserError> {
    ///         Ok(MessageRewrite::Drop)
    ///     }
    /// }
    ///
    /// # fn main() -> anyhow::Result<()> {
    /// # let input = File::open("input.dem")?;
    /// # let output = File::create("output.dem")?;
    /// let mut writer = DemoWriter::from_reader(input, output)?;
    /// writer.register_rewriter::<RemoveChat>();
    /// writer.run()?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn register_rewriter<T>(&mut self) -> Rc<RefCell<T>>
    where
        T: DemoRewriter + Default + 'a,
    {
        self.add_rewriter(T::default())
    }

    #[cfg(test)]
    pub(crate) fn matches_field(&self, class: &str, field: Option<&str>) -> bool {
        self.entity_rewrite
            .filters
            .iter()
            .any(|filter| (filter.matches)(class, field))
    }

    pub(crate) fn should_rewrite_entity(&mut self, event: EntityEvents, entity: &Entity) -> bool {
        let mut any = false;
        for (mut handler, filter) in self
            .rewriters
            .subscribers(RewriteInterests::ENTITY_FIELDS)
            .zip(&mut self.entity_rewrite.filters)
        {
            let allowed = handler.should_rewrite_entity(&self.parser.context, event, entity);
            if filter.standalone {
                if !allowed {
                    return false;
                }
                continue;
            }
            filter.enabled = allowed && (filter.matches)(entity.class().name(), None);
            any |= filter.enabled;
        }
        any
    }

    fn should_track_entity(&mut self, event: EntityEvents, entity: &Entity) -> bool {
        let mut requested = false;
        let mut has_handler = false;
        for (mut handler, filter) in self
            .rewriters
            .subscribers(RewriteInterests::ENTITY_FIELDS)
            .zip(&self.entity_rewrite.filters)
        {
            let track = handler.should_track_entity(&self.parser.context, event, entity);
            if filter.standalone {
                if !track {
                    return false;
                }
            } else {
                has_handler = true;
                requested |= track;
            }
        }
        requested || !has_handler
    }

    fn replace_entity_field(
        &mut self,
        event: EntityEvents,
        entity: &Entity,
        field_name: &str,
        path: &FieldPath,
        value: &FieldValue,
    ) -> Option<FieldValue> {
        let ctx = &self.parser.context;
        self.rewriters
            .subscribers(RewriteInterests::ENTITY_FIELDS)
            .zip(&self.entity_rewrite.filters)
            .filter(|(_, filter)| filter.enabled)
            .find_map(|(mut rewriter, _)| {
                rewriter.replace_entity_field_by_path(
                    ctx,
                    event,
                    entity,
                    field_name,
                    Some(path),
                    value,
                )
            })
    }

    fn has_rewriters(&self, interests: RewriteInterests) -> bool {
        self.rewriters.has(interests)
    }

    fn rewrites_entity_fields(&self) -> bool {
        self.has_rewriters(RewriteInterests::ENTITY_FIELDS)
    }

    fn rewrites_string_table_entries(&self) -> bool {
        self.has_rewriters(RewriteInterests::STRING_TABLE_ENTRIES)
    }

    fn needs_string_table_context(&self) -> bool {
        self.rewrites_entity_fields() || self.rewrites_string_table_entries()
    }

    fn needs_packet_scan(&self) -> bool {
        self.has_rewriters(RewriteInterests::PACKET_MESSAGE | RewriteInterests::PACKET_MESSAGES)
            || self.rewrites_entity_fields()
            || self.rewrites_string_table_entries()
            || self.has_rewriters(
                RewriteInterests::SVC_CREATE_STRING_TABLE
                    | RewriteInterests::SVC_UPDATE_STRING_TABLE,
            )
    }

    fn needs_svc_packet_scan(&self) -> bool {
        self.needs_string_table_context()
            || self.has_rewriters(
                RewriteInterests::SVC_CREATE_STRING_TABLE
                    | RewriteInterests::SVC_UPDATE_STRING_TABLE,
            )
    }

    fn needs_packet_state(&self) -> bool {
        self.needs_string_table_context()
    }

    fn needs_class_metadata(&self) -> bool {
        self.rewrites_entity_fields()
    }

    fn needs_demo_string_table_scan(&self) -> bool {
        self.needs_string_table_context()
            || self.has_rewriters(RewriteInterests::DEMO_STRING_TABLES)
    }

    fn needs_demo_string_table_state(&self) -> bool {
        self.rewrites_string_table_entries()
    }

    /// Returns the wrapped parser and output target.
    pub fn into_parts(self) -> (Parser<'a, R>, W) {
        (self.parser, self.writer)
    }
}

impl<'a, W> DemoWriter<'a, SliceReader<'a>, W>
where
    W: Write + Seek,
{
    /// Creates a demo writer from replay bytes and an output target.
    ///
    /// This is a convenience wrapper around [`Parser::from_slice`] and
    /// [`DemoWriter::new`].
    pub fn from_slice(replay: &'a [u8], writer: W) -> Result<Self, ParserError> {
        Ok(Self::new(Parser::from_slice(replay)?, writer))
    }
}

impl<S, W> DemoWriter<'static, SeekableReader<S>, W>
where
    S: std::io::Read + std::io::Seek,
    W: Write + Seek,
{
    /// Creates a demo writer from a seekable reader and an output target.
    ///
    /// This is a convenience wrapper around [`Parser::from_reader`] and
    /// [`DemoWriter::new`].
    pub fn from_reader(reader: S, writer: W) -> Result<Self, ParserError> {
        Ok(Self::new(Parser::from_reader(reader)?, writer))
    }
}
