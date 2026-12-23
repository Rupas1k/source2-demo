use super::{DemoWriter, INSTANCE_BASELINE_TABLE};
use crate::entity::field::Encode;
use crate::entity::{Entity, EntityEvents};
use crate::error::ParserError;
use crate::proto::{c_demo_string_tables::ItemsT, CDemoStringTables};
use crate::stream::copy::copy_original_bits;
use crate::stream::reader::{MessageReader, SliceReader};
use crate::stream::writer::{BitsWriter, BitstreamWriter};
use std::io::{Seek, Write};

impl<'a, R, W> DemoWriter<'a, R, W>
where
    R: MessageReader,
    W: Write + Seek,
{
    pub(crate) fn rewrite_instance_baselines(
        &mut self,
        msg: &mut CDemoStringTables,
    ) -> Result<bool, ParserError> {
        let mut changed = false;
        for table in msg.tables.iter_mut() {
            if table.table_name() != INSTANCE_BASELINE_TABLE {
                continue;
            }
            changed |= self.rewrite_instance_baseline_items(&mut table.items)?;
        }
        Ok(changed)
    }

    fn rewrite_instance_baseline_items(
        &mut self,
        items: &mut [ItemsT],
    ) -> Result<bool, ParserError> {
        let mut changed = false;
        for item in items.iter_mut() {
            let Some(class_id) = item
                .str
                .as_deref()
                .and_then(|value| value.parse::<i32>().ok())
            else {
                continue;
            };

            if class_id < 0 {
                continue;
            }

            let Some(data) = item.data.as_deref() else {
                continue;
            };

            if let Some(rewritten) = self.rewrite_instance_baseline_data(class_id, data)? {
                item.data = Some(rewritten);
                changed = true;
            }
        }

        Ok(changed)
    }

    pub(crate) fn rewrite_instance_baseline_data(
        &mut self,
        class_id: i32,
        data: &[u8],
    ) -> Result<Option<Vec<u8>>, ParserError> {
        let Some(class) = self
            .parser
            .context
            .classes
            .classes_vec
            .get(class_id as usize)
            .cloned()
        else {
            return Ok(None);
        };

        let mut entity = Entity::new(0, 0, class, Default::default());
        if !self.should_rewrite_entity(EntityEvents::Created, &entity) {
            return Ok(None);
        }

        let mut reader = SliceReader::new(data);
        self.entity_rewrite.read_paths(&mut reader);
        self.entity_rewrite
            .decode_tracked_fields(&mut reader, &mut entity);
        let mut decoded_fields = std::mem::take(&mut self.entity_rewrite.decoded_fields);

        let mut out = Vec::new();
        let mut writer = BitstreamWriter::new(&mut out);
        let mut copy_start = 0;
        for field in decoded_fields.drain(..) {
            let (decoder, _) = entity.class.serializer.get_decoder(&field.fp);
            let replacement = self.replace_entity_field(
                EntityEvents::Created,
                &entity,
                &field.name,
                &field.fp,
                entity
                    .state
                    .get_value(&field.fp)
                    .expect("decoded field value"),
            );

            if let Some(next_value) = replacement {
                copy_original_bits(
                    data,
                    copy_start,
                    field.value_start - copy_start,
                    &mut writer,
                )?;
                decoder.encode(&mut writer, &next_value)?;
                entity.state.set(&field.fp, next_value, field.container);
                copy_start = field.value_end;
            }
        }
        self.entity_rewrite.decoded_fields = decoded_fields;
        if copy_start == 0 {
            return Ok(None);
        }
        copy_original_bits(data, copy_start, data.len() * 8 - copy_start, &mut writer)?;
        writer.flush()?;
        drop(writer);
        Ok(Some(out))
    }
}
