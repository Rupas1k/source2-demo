use crate::entity::field::*;
use crate::entity::*;
use crate::error::{ParserError, StringTableError};
use crate::game::Game;
#[cfg(feature = "entity-field-updates")]
use crate::metadata::EntityFieldUpdate;
use crate::proto::*;
use crate::stream::reader::{BitsReader, MessageReader, SliceReader};
#[cfg(feature = "entity-field-updates")]
use crate::Interests;
use crate::{try_observers, Parser, StringTable};
use std::cell::RefCell;
#[cfg(feature = "entity-field-updates")]
use std::fmt::Write;

pub trait SvcMsg {
    fn server_info(&mut self, server_info: CSvcMsgServerInfo) -> Result<(), ParserError>;

    fn create_string_table(
        &mut self,
        string_table: CSvcMsgCreateStringTable,
    ) -> Result<(), ParserError>;

    fn update_string_table(
        &mut self,
        string_table: CSvcMsgUpdateStringTable,
    ) -> Result<(), ParserError>;

    fn packet_entities(&mut self, msg: &[u8]) -> Result<(), ParserError>;

    fn entity_created(
        &mut self,
        reader: &mut SliceReader,
        index: usize,
        bits: Option<usize>,
    ) -> Result<(), ParserError>;

    fn entity_updated<const SELECT: bool>(
        &mut self,
        reader: &mut SliceReader,
        index: usize,
        bits: Option<usize>,
    ) -> Result<(), ParserError>;

    fn entity_deleted(&mut self, index: usize) -> Result<(), ParserError>;
}

impl<'a, R> SvcMsg for Parser<'a, R>
where
    R: MessageReader,
{
    fn server_info(&mut self, server_info: CSvcMsgServerInfo) -> Result<(), ParserError> {
        self.context.classes.class_id_size =
            (f64::log2(server_info.max_classes() as f64) + 1.0) as u32;

        let game_dir = server_info.game_dir();
        self.context.game = Game::from_game_dir(game_dir);

        let Some(game_prefix) = self.context.game.and_then(Game::build_prefix) else {
            return Ok(());
        };

        if let Some(start) = game_dir.find(game_prefix) {
            let start = start + game_prefix.len();
            if let Some(end) = game_dir[start..].find('/') {
                let build_str = &game_dir[start..start + end];
                let build = build_str.parse::<u32>().unwrap();
                self.context.game_build = build;
            }
        }
        Ok(())
    }

    fn create_string_table(
        &mut self,
        string_table: CSvcMsgCreateStringTable,
    ) -> Result<(), ParserError> {
        let mut table = StringTable {
            index: self.context.string_tables.tables.len() as i32,
            name: string_table.name().into(),
            items: vec![],
            user_data_fixed_size: string_table.user_data_fixed_size(),
            user_data_size: string_table.user_data_size(),
            flags: string_table.flags() as u32,
            var_int_bit_counts: string_table.using_varint_bitcounts(),
            keys: RefCell::new(vec![String::default(); 32]),
        };

        let table_index = table.index as usize;

        let buf = if string_table.data_compressed() {
            let mut decoder = snap::raw::Decoder::new();
            decoder.decompress_vec(string_table.string_data())?
        } else {
            string_table.string_data().into()
        };

        let modified = table.parse(
            &mut self.context.baselines,
            buf.as_slice(),
            string_table.num_entries(),
        )?;

        self.context
            .string_tables
            .name_to_table
            .insert(table.name().into(), table.index as usize);
        self.context.string_tables.tables.push(table);

        try_observers!(
            self,
            STRING_TABLE_ENTRIES,
            on_string_table(
                &self.context,
                &self.context.string_tables.tables[table_index],
                modified.as_slice()
            )
        )?;

        Ok(())
    }

    fn update_string_table(
        &mut self,
        string_table: CSvcMsgUpdateStringTable,
    ) -> Result<(), ParserError> {
        let table_id = string_table.table_id();
        let modified = {
            let table = self
                .context
                .string_tables
                .tables
                .get_mut(table_id as usize)
                .ok_or(StringTableError::TableNotFoundById(table_id))?;

            table.parse(
                &mut self.context.baselines,
                string_table.string_data(),
                string_table.num_changed_entries(),
            )?
        };

        try_observers!(
            self,
            STRING_TABLE_ENTRIES,
            on_string_table(
                &self.context,
                self.context.string_tables.get_by_id(table_id as usize)?,
                modified.as_slice()
            )
        )?;

        Ok(())
    }

    fn packet_entities(&mut self, msg: &[u8]) -> Result<(), ParserError> {
        let packet_entities = PacketEntities::parse(msg)?;
        #[cfg(feature = "entity-field-selection")]
        if !self.field_selection.is_empty() {
            return self.decode_entities::<true>(&packet_entities);
        }
        self.decode_entities::<false>(&packet_entities)
    }

    fn entity_created(
        &mut self,
        reader: &mut SliceReader,
        index: usize,
        bits: Option<usize>,
    ) -> Result<(), ParserError> {
        let class_id = reader.read_bits_unchecked(self.context.classes.class_id_size) as i32;
        let serial = reader.read_bits_unchecked(17);
        let _ = reader.read_var_u32();

        let class = self
            .context
            .classes
            .get_by_id_rc(class_id as usize)?
            .clone();

        let entity_baseline = self
            .context
            .baselines
            .states
            .entry(class_id)
            .or_insert_with(|| {
                let mut state = FieldState::default();
                if let Some(baseline) = self.context.baselines.baselines.get(&class_id) {
                    self.field_reader.read_class_fields(
                        &mut SliceReader::new(baseline.as_ref()),
                        &class,
                        &mut state,
                        None,
                    );
                }
                state
            })
            .clone();

        debug_assert!(
            index < self.context.entities.entities_vec.len(),
            "Entity index out of bounds"
        );

        let entity = &mut self.context.entities.entities_vec[index];
        entity.index = index as u32;
        entity.serial = serial;
        entity.class = class.clone();
        entity.state = entity_baseline;

        #[cfg(feature = "entity-field-updates")]
        self.read_entity_fields(reader, index, bits, EntityEvents::Created)?;
        #[cfg(not(feature = "entity-field-updates"))]
        self.field_reader
            .read_class_fields(reader, &entity.class, &mut entity.state, bits);

        try_observers!(
            self,
            ENTITY_EVENTS,
            on_entity(
                &self.context,
                EntityEvents::Created,
                &self.context.entities.entities_vec[index]
            )
        )?;

        Ok(())
    }

    fn entity_updated<const SELECT: bool>(
        &mut self,
        reader: &mut SliceReader,
        index: usize,
        bits: Option<usize>,
    ) -> Result<(), ParserError> {
        #[cfg(feature = "entity-field-updates")]
        self.read_entity_fields(reader, index, bits, EntityEvents::Updated)?;
        #[cfg(not(feature = "entity-field-updates"))]
        {
            let entity = &mut self.context.entities.entities_vec[index];
            if SELECT {
                self.field_reader
                    .read_class_fields(reader, &entity.class, &mut entity.state, bits);
            } else {
                self.field_reader
                    .read_fields(reader, &entity.class.serializer, &mut entity.state);
            }
        }

        try_observers!(
            self,
            ENTITY_EVENTS,
            on_entity(
                &self.context,
                EntityEvents::Updated,
                &self.context.entities.entities_vec[index]
            )
        )?;

        Ok(())
    }

    fn entity_deleted(&mut self, index: usize) -> Result<(), ParserError> {
        try_observers!(
            self,
            ENTITY_EVENTS,
            on_entity(
                &self.context,
                EntityEvents::Deleted,
                &self.context.entities.entities_vec[index]
            )
        )?;

        self.context.entities.entities_vec[index].index = u32::MAX;

        Ok(())
    }
}

/// The three `CSVCMsg_PacketEntities` fields the entity decoder reads.
///
/// The bytes stay in the packet buffer. Prost would copy `entity_data` and
/// `serialized_entities` into new vectors on every packet.
struct PacketEntities<'a> {
    updated_entries: i32,
    entity_data: &'a [u8],
    serialized_entities: &'a [u8],
}

impl<'a> PacketEntities<'a> {
    fn parse(mut buf: &'a [u8]) -> Result<Self, ParserError> {
        use source2_demo_protobufs::prost::encoding::{
            check_wire_type, decode_key, decode_length_delimiter, decode_varint, skip_field,
            DecodeContext, WireType,
        };

        let mut updated_entries = 0i32;
        let mut entity_data: &'a [u8] = &[];
        let mut serialized_entities: &'a [u8] = &[];
        while !buf.is_empty() {
            let (tag, wire_type) = decode_key(&mut buf)?;
            match tag {
                2 => {
                    check_wire_type(WireType::Varint, wire_type)?;
                    updated_entries = decode_varint(&mut buf)? as i32;
                }
                7 | 13 => {
                    check_wire_type(WireType::LengthDelimited, wire_type)?;
                    let len = decode_length_delimiter(&mut buf)?;
                    if len > buf.len() {
                        return Err(ParserError::InvalidFrame("truncated packet entities"));
                    }
                    let (data, rest) = buf.split_at(len);
                    buf = rest;
                    if tag == 7 {
                        entity_data = data;
                    } else {
                        serialized_entities = data;
                    }
                }
                _ => skip_field(wire_type, tag, &mut buf, DecodeContext::default())?,
            }
        }
        Ok(Self {
            updated_entries,
            entity_data,
            serialized_entities,
        })
    }
}

impl<R: MessageReader> Parser<'_, R> {
    // Choose the decoding path once per packet so full state needs no per-entity filter checks.
    fn decode_entities<const SELECT: bool>(
        &mut self,
        packet_entities: &PacketEntities<'_>,
    ) -> Result<(), ParserError> {
        let mut reader = SliceReader::new(packet_entities.entity_data);
        let mut lengths = packet_entities.serialized_entities;
        let use_lengths = SELECT && !lengths.is_empty();

        let mut index = usize::MAX;

        for _ in 0..packet_entities.updated_entries {
            index = index.wrapping_add((reader.read_ubit_var() + 1) as usize);

            let cmd = reader.read_bits(2);

            // Creates and updates each have one length. Deletes have none.
            let bits = if use_lengths && cmd & 1 == 0 {
                Some(source2_demo_protobufs::prost::encoding::decode_varint(&mut lengths)? as usize)
            } else {
                None
            };
            match EntityEvents::from_cmd(cmd) {
                EntityEvents::Created => self.entity_created(&mut reader, index, bits)?,
                EntityEvents::Updated => self.entity_updated::<SELECT>(&mut reader, index, bits)?,
                EntityEvents::Deleted => self.entity_deleted(index)?,
            }
        }

        Ok(())
    }
}

#[cfg(feature = "entity-field-updates")]
impl<'a, R> Parser<'a, R>
where
    R: MessageReader,
{
    pub(crate) fn read_entity_fields(
        &mut self,
        reader: &mut SliceReader,
        index: usize,
        bits: Option<usize>,
        event: EntityEvents,
    ) -> Result<(), ParserError> {
        self.field_recipients.clear();
        if self.anyone_interested(Interests::ENTITY_FIELD_UPDATES) {
            let entity = &self.context.entities.entities_vec[index];
            for (i, (observer, mask)) in self.observers.iter().zip(&self.observer_masks).enumerate()
            {
                if mask.contains(Interests::ENTITY_FIELD_UPDATES)
                    && observer.should_capture_entity_fields_with_context(
                        &self.context,
                        event,
                        entity,
                    )
                {
                    self.field_recipients
                        .push(crate::parser::FieldUpdateRecipient {
                            observer: i,
                            names: observer.field_capture_filter(),
                            paths: observer.field_path_filter(),
                        });
                }
            }
        }
        let entity = &mut self.context.entities.entities_vec[index];
        let class = &entity.class;
        let serializer = &class.serializer;
        if self.field_recipients.is_empty() {
            self.field_reader
                .read_class_fields(reader, class, &mut entity.state, bits);
            return Ok(());
        }

        let class_name = class.name();
        let capture_all = self
            .field_recipients
            .iter()
            .any(|recipient| recipient.names.is_none() && recipient.paths.is_none());

        let mut updates = std::mem::take(&mut self.field_updates);
        let mut count = 0;
        self.field_reader.read_fields_with(
            reader,
            class,
            &mut entity.state,
            bits,
            |path, previous, value| {
                let mut resolved = None;
                if !capture_all {
                    let matched = self.field_recipients.iter().any(|recipient| {
                        if recipient.paths.is_some_and(|matches| matches(class, path)) {
                            return true;
                        }
                        let Some(matches) = recipient.names else {
                            return false;
                        };
                        let name = resolved.get_or_insert_with(|| serializer.get_name(path));
                        matches(class_name, name)
                    });
                    if !matched {
                        return;
                    }
                }
                let name = resolved.unwrap_or_else(|| serializer.get_name(path));
                let field_type = serializer.get_type(path);
                if let Some(update) = updates.get_mut(count) {
                    path.as_slice().clone_into(&mut update.path);
                    name.as_ref().clone_into(&mut update.name);
                    update.field_type.clear();
                    write!(update.field_type, "{field_type}").unwrap();
                    update.before = previous.take();
                    update.after = value.clone();
                } else {
                    updates.push(EntityFieldUpdate {
                        path: path.as_slice().to_vec(),
                        name: name.to_string(),
                        field_type: field_type.to_string(),
                        before: previous.take(),
                        after: value.clone(),
                    });
                }
                count += 1;
            },
        );
        for recipient in &self.field_recipients {
            self.observers[recipient.observer].on_entity_field_updates(
                &self.context,
                &self.context.entities.entities_vec[index],
                &updates[..count],
            )?;
        }
        // Reuse small batches without retaining every field from a large snapshot.
        updates.truncate(32);
        self.field_updates = updates;
        Ok(())
    }
}
