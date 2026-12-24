use super::{
    DecodedEntityField, DemoWriter, EntityRewriteState, FieldReplacement, FieldRewriteFilter,
};
use crate::entity::field::{Decode, Encode, FieldPath, FieldState, Skip};
use crate::entity::{Entity, EntityEvents};
use crate::error::ParserError;
use crate::proto::{CSvcMsgPacketEntities, Message};
use crate::stream::copy::{bit_position, copy_original_bits};
use crate::stream::reader::{BitsReader, MessageReader, PacketEntities, SliceReader};
use crate::stream::writer::{BitsWriter, BitstreamWriter};
use crate::{Class, HashMap};
use source2_demo_protobufs::prost::encoding::{decode_varint, encode_varint};
use std::io::{Seek, Write};
use std::rc::Rc;

// Cache only static filters. A match still runs the actual callbacks.
pub(super) struct ClassFilterCache {
    class: Rc<Class>,
    pub(super) handlers: Box<[usize]>,
    // Root fields are dense. The outer Option marks a populated slot,
    // and a missing name in that slot means no filter matched.
    roots: Vec<Option<Option<Rc<str>>>>,
    nested: HashMap<FieldPath, Option<Rc<str>>>,
}

impl ClassFilterCache {
    fn new(class: &Rc<Class>, filters: &[FieldRewriteFilter]) -> Self {
        let handlers: Box<[_]> = filters
            .iter()
            .enumerate()
            .filter(|(_, filter)| !filter.standalone && (filter.matches)(class.name(), None))
            .map(|(index, _)| index)
            .collect();
        let roots = if handlers.is_empty() {
            Vec::new()
        } else {
            vec![None; class.serializer.fields.len()]
        };
        Self {
            class: class.clone(),
            handlers,
            roots,
            nested: HashMap::default(),
        }
    }

    fn matching_name(&mut self, filters: &[FieldRewriteFilter], fp: &FieldPath) -> Option<Rc<str>> {
        let class = &self.class;
        let matching = || self.handlers.iter().map(|&i| &filters[i]);
        let resolve = || {
            let path_hit =
                matching().any(|filter| filter.paths.is_some_and(|matches| matches(class, fp)));
            let uses_name = matching().any(|filter| filter.uses_name);
            if !path_hit && !uses_name {
                return None;
            }
            let name = class.serializer.get_name(fp);
            (path_hit
                || matching()
                    .any(|filter| filter.uses_name && (filter.matches)(class.name(), Some(&name))))
            .then_some(name)
        };
        if fp.last == 0 {
            self.roots[fp.path[0] as usize]
                .get_or_insert_with(resolve)
                .clone()
        } else {
            self.nested.entry(*fp).or_insert_with(resolve).clone()
        }
    }
}

impl EntityRewriteState {
    pub(super) fn has_field_handlers(&mut self, class: &Rc<Class>) -> bool {
        let cache = self
            .filter_cache
            .entry(class.id())
            .or_insert_with(|| ClassFilterCache::new(class, &self.filters));
        if !Rc::ptr_eq(&cache.class, class) {
            *cache = ClassFilterCache::new(class, &self.filters);
        }
        !cache.handlers.is_empty()
    }

    pub(super) fn read_paths(&mut self, reader: &mut SliceReader) {
        self.rewrite_paths.clear();
        self.field_path_codec
            .read_paths(reader, |fp| self.rewrite_paths.push(fp));
    }

    pub(super) fn decode_tracked_fields(&mut self, reader: &mut SliceReader, entity: &mut Entity) {
        let class = &entity.class;
        self.decoded_fields.clear();
        let cache = self
            .filter_cache
            .get_mut(&class.id())
            .expect("class filter");
        let mut decode = |reader: &mut SliceReader, fp: &FieldPath| {
            let (decoder, container) = class.serializer.get_decoder(fp);
            let value_start = bit_position(reader);
            let value = decoder.decode(reader);
            if let Some(name) = cache.matching_name(&self.filters, fp) {
                self.decoded_fields.push(DecodedEntityField {
                    fp: *fp,
                    container,
                    name,
                    value_start,
                    value_end: bit_position(reader),
                });
            }
            (value, container)
        };
        #[cfg(feature = "entity-field-selection")]
        if let Some(mask) = &class.selected {
            for fp in &self.rewrite_paths {
                if mask.retains(fp) {
                    let (value, container) = decode(reader, fp);
                    entity.state.set(fp, value, container);
                } else {
                    class.serializer.get_decoder(fp).0.skip(reader);
                }
            }
            return;
        }
        entity
            .state
            .set_fields(&self.rewrite_paths, |fp| decode(reader, fp));
    }
}

/// Copies serialized-entity length varints up to `length_index` and replaces
/// that entry with the rewritten bit length.
fn adjust_serialized_entity_length(
    lengths: &mut Vec<u8>,
    remaining: &mut &[u8],
    next_index: &mut usize,
    length_index: usize,
    written: u64,
    consumed: u64,
) -> Result<(), ParserError> {
    let before = *remaining;
    while *next_index < length_index {
        decode_varint(remaining)?;
        *next_index += 1;
    }
    lengths.extend_from_slice(&before[..before.len() - remaining.len()]);
    let bits = decode_varint(remaining)?;
    encode_varint(bits + written - consumed, lengths);
    *next_index += 1;
    Ok(())
}

impl<'a, R, W> DemoWriter<'a, R, W>
where
    R: MessageReader,
    W: Write + Seek,
{
    pub(crate) fn rewrite_svc_packet_entities(
        &mut self,
        msg: &[u8],
    ) -> Result<Option<Vec<u8>>, ParserError> {
        let mut packet_entities = CSvcMsgPacketEntities::decode(msg)?;
        let Some(entity_data) = packet_entities.entity_data.as_deref() else {
            return Ok(None);
        };

        let (rewritten, changed) = self.rewrite_entity_data(
            entity_data,
            packet_entities.updated_entries(),
            packet_entities.serialized_entities.as_mut(),
        )?;
        if changed {
            packet_entities.entity_data = Some(rewritten);
            Ok(Some(packet_entities.encode_to_vec()))
        } else {
            Ok(None)
        }
    }

    pub(crate) fn rewrite_entity_data(
        &mut self,
        entity_data: &[u8],
        updated_entries: i32,
        serialized: Option<&mut Vec<u8>>,
    ) -> Result<(Vec<u8>, bool), ParserError> {
        let mut reader = SliceReader::new(entity_data);
        self.entity_rewrite.replacements.clear();
        self.entity_rewrite.length_index = 0;
        let mut lengths = serialized
            .as_deref()
            .map(Vec::as_slice)
            .filter(|v| self.parser.selects_fields() && !v.is_empty());
        let mut index = usize::MAX;

        for _ in 0..updated_entries {
            let delta = reader.read_ubit_var();
            index = index.wrapping_add((delta + 1) as usize);

            let cmd = reader.read_bits(2);

            let bits = PacketEntities::next_field_bits(&mut lengths, cmd)?;
            match EntityEvents::from_cmd(cmd) {
                EntityEvents::Created => {
                    self.rewrite_entity_created(&mut reader, index, bits)?;
                }
                EntityEvents::Updated => {
                    self.rewrite_entity_updated(&mut reader, index, bits);
                }
                EntityEvents::Deleted => {
                    self.parser.context.entities.entities_vec[index].index = u32::MAX;
                    continue;
                }
            }
            self.entity_rewrite.length_index += 1;
        }

        if self.entity_rewrite.replacements.is_empty() {
            return Ok((Vec::new(), false));
        }

        let mut out = Vec::with_capacity(entity_data.len());
        let mut writer = BitstreamWriter::new(&mut out);
        let mut copy_start = 0;
        let replacements = &mut self.entity_rewrite.replacements;
        let original = serialized.as_deref().map_or(&[][..], Vec::as_slice);
        let mut remaining = original;
        let mut lengths = Vec::new();
        let mut next_index = 0;
        for group in replacements.chunk_by(|a, b| a.length_index == b.length_index) {
            let start = writer.bit_position();
            let input_start = copy_start;
            for replacement in group {
                copy_original_bits(
                    entity_data,
                    copy_start,
                    replacement.value_start - copy_start,
                    &mut writer,
                )?;
                let (decoder, _) = replacement.serializer.get_decoder(&replacement.fp);
                decoder.encode(&mut writer, &replacement.value)?;
                copy_start = replacement.value_end;
            }
            let written = writer.bit_position() - start;
            let consumed = copy_start - input_start;
            if written != consumed && !original.is_empty() {
                // Only creates and updates have lengths. Copy untouched varints verbatim.
                adjust_serialized_entity_length(
                    &mut lengths,
                    &mut remaining,
                    &mut next_index,
                    group[0].length_index,
                    written as u64,
                    consumed as u64,
                )?;
            }
        }
        if !lengths.is_empty() {
            lengths.extend_from_slice(remaining);
            if let Some(target) = serialized {
                *target = lengths;
            }
        }
        replacements.clear();
        copy_original_bits(
            entity_data,
            copy_start,
            entity_data.len() * 8 - copy_start,
            &mut writer,
        )?;
        writer.flush()?;
        drop(writer);
        Ok((out, true))
    }

    fn rewrite_entity_created(
        &mut self,
        reader: &mut SliceReader<'_>,
        index: usize,
        bits: Option<usize>,
    ) -> Result<(), ParserError> {
        let class_id = reader.read_bits(self.parser.context.classes.class_id_size) as i32;

        let serial = reader.read_bits(17);

        let _ = reader.read_var_u32();

        let class = self
            .parser
            .context
            .classes
            .get_by_id_rc(class_id as usize)?
            .clone();

        let state = self.parser.entity_baseline_state(&class);
        let mut entity = Entity::new(index as u32, serial, class, state);

        self.rewrite_fields(reader, EntityEvents::Created, &mut entity, bits);
        self.parser.context.entities.entities_vec[index] = entity;
        Ok(())
    }

    fn rewrite_entity_updated(
        &mut self,
        reader: &mut SliceReader<'_>,
        index: usize,
        bits: Option<usize>,
    ) {
        let class = self.parser.context.entities.entities_vec[index]
            .class
            .clone();
        let placeholder = Entity {
            index: u32::MAX,
            serial: 0,
            class,
            state: FieldState::default(),
        };
        let mut entity = std::mem::replace(
            &mut self.parser.context.entities.entities_vec[index],
            placeholder,
        );
        self.rewrite_fields(reader, EntityEvents::Updated, &mut entity, bits);
        self.parser.context.entities.entities_vec[index] = entity;
    }

    fn rewrite_fields(
        &mut self,
        reader: &mut SliceReader<'_>,
        event: EntityEvents,
        entity: &mut Entity,
        bits: Option<usize>,
    ) {
        let track = self.should_track_entity(event, entity);
        let rewrite = self.entity_rewrite.has_field_handlers(&entity.class);
        if !rewrite && track {
            self.parser.field_reader.read_class_fields(
                reader,
                &entity.class,
                &mut entity.state,
                bits,
            );
            return;
        }
        self.entity_rewrite.read_paths(reader);
        if !rewrite {
            for fp in &self.entity_rewrite.rewrite_paths {
                let (decoder, _) = entity.class.serializer.get_decoder(fp);
                decoder.skip(reader);
            }
            entity.state = FieldState::default();
            return;
        }

        if !track {
            for i in 0..self.entity_rewrite.rewrite_paths.len() {
                let fp = self.entity_rewrite.rewrite_paths[i];
                let (decoder, container) = entity.class.serializer.get_decoder(&fp);
                let cache = self
                    .entity_rewrite
                    .filter_cache
                    .get_mut(&entity.class.id())
                    .expect("class filter");
                let Some(name) = cache.matching_name(&self.entity_rewrite.filters, &fp) else {
                    decoder.skip(reader);
                    continue;
                };
                let value_start = bit_position(reader);
                let value = decoder.decode(reader);
                let value_end = bit_position(reader);

                if let Some(next_value) =
                    self.replace_entity_field(event, entity, &name, &fp, &value)
                {
                    entity.state.set(&fp, next_value.clone(), container);
                    self.entity_rewrite.replacements.push(FieldReplacement {
                        length_index: self.entity_rewrite.length_index,
                        serializer: entity.class.serializer.clone(),
                        fp,
                        value: next_value,
                        value_start,
                        value_end,
                    });
                }
            }
            entity.state = FieldState::default();
            return;
        }

        self.entity_rewrite.decode_tracked_fields(reader, entity);
        let mut decoded_fields = std::mem::take(&mut self.entity_rewrite.decoded_fields);
        for field in decoded_fields.drain(..) {
            let Some(value) = entity.state.get_value(&field.fp) else {
                continue;
            };
            let replacement =
                self.replace_entity_field(event, entity, &field.name, &field.fp, value);

            if let Some(next_value) = replacement {
                entity
                    .state
                    .set(&field.fp, next_value.clone(), field.container);
                self.entity_rewrite.replacements.push(FieldReplacement {
                    length_index: self.entity_rewrite.length_index,
                    serializer: entity.class.serializer.clone(),
                    fp: field.fp,
                    value: next_value,
                    value_start: field.value_start,
                    value_end: field.value_end,
                });
            }
        }
        self.entity_rewrite.decoded_fields = decoded_fields;
    }
}
