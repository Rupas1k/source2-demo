use crate::entity::field::*;
use crate::entity::Class;
use crate::error::{ClassError, ParserError, StringTableError};
#[cfg(any(feature = "dota", feature = "deadlock", feature = "cs2"))]
use crate::game::Game;
use crate::parser::DemoMessages;
use crate::parser::Parser;
use crate::proto::*;
use crate::stream::reader::{BitsReader, MessageReader, SliceReader};
use crate::try_observers;
use crate::StringTableRow;
use crate::{HashMap, Interests};
use std::rc::Rc;

pub trait DemoCommands {
    fn dem_send_tables(&mut self, send_tables: CDemoSendTables) -> Result<(), ParserError>;

    fn dem_class_info(&mut self, class_info: CDemoClassInfo) -> Result<(), ParserError>;

    fn dem_packet(&mut self, data: &[u8]) -> Result<(), ParserError>;

    fn dem_full_packet(&mut self, payload: &[u8]) -> Result<(), ParserError>;

    fn dem_string_tables(&mut self, string_tables: CDemoStringTables) -> Result<(), ParserError>;

    fn dem_stop(&mut self) -> Result<(), ParserError> {
        Ok(())
    }
}

impl<'a, R> DemoCommands for Parser<'a, R>
where
    R: MessageReader,
{
    fn dem_send_tables(&mut self, send_tables: CDemoSendTables) -> Result<(), ParserError> {
        let serializers = &mut self.context.serializers;

        let mut reader = SliceReader::new(send_tables.data());
        let amount = reader.read_var_u32();
        let buf = reader.read_bytes(amount);

        let fs = CSvcMsgFlattenedSerializer::decode(buf.as_slice())?;

        let resolve = |p: Option<i32>| -> &str {
            if let Some(i) = p {
                return &fs.symbols[i as usize];
            }
            ""
        };

        let mut fields: Vec<Rc<Field>> = vec![];
        let mut field_types: HashMap<&str, Rc<FieldType>> = HashMap::default();
        let mut symbols: HashMap<i32, Rc<str>> = HashMap::default();

        for s in fs.serializers.iter() {
            let ser_name = resolve(s.serializer_name_sym);
            let mut serializer = Serializer::default();

            for i in s.fields_index.iter().map(|&x| x as usize) {
                let current_field = &fs.fields[i];
                let field_serializer_name = resolve(current_field.field_serializer_name_sym);

                if i >= fields.len() {
                    let var_type_str = resolve(current_field.var_type_sym);
                    let var_name = resolve(current_field.var_name_sym);
                    let send_node = current_field.send_node_sym.and_then(|symbol| {
                        let value = fs.symbols[symbol as usize].as_str();
                        if value.is_empty() || value == "(root)" {
                            return None;
                        }

                        symbols
                            .entry(symbol)
                            .or_insert_with(|| value.into())
                            .clone()
                            .into()
                    });

                    let current_field_serializer = serializers.get(field_serializer_name);

                    let field_type = field_types
                        .entry(var_type_str)
                        .or_insert_with(|| Rc::new(FieldType::new(var_type_str)))
                        .clone();

                    let properties = FieldProperties {
                        encoder: match var_name {
                            "m_flSimulationTime" | "m_flAnimTime" => Some(FieldEncoder::SimTime),
                            "m_flRuneTime" => Some(FieldEncoder::RuneTime),
                            _ => FieldEncoder::from_str(resolve(current_field.var_encoder_sym)),
                        },
                        encoder_flags: current_field.encode_flags(),
                        bit_count: current_field.bit_count(),
                        low_value: current_field.low_value(),
                        high_value: current_field.high_value(),
                    };

                    let model = if let Some(ser) = current_field_serializer {
                        if field_type.pointer {
                            FieldModel::Pointer(ser.clone())
                        } else {
                            FieldModel::Vector(ser.clone())
                        }
                    } else if matches!(
                        field_type.base.as_ref(),
                        "CUtlVector" | "CNetworkUtlVectorBase" | "CUtlVectorEmbeddedNetworkVar"
                    ) {
                        FieldModel::ValueVector(FieldDecoder::from_field(
                            field_type.generic.as_ref().unwrap(),
                            properties,
                        ))
                    } else if field_type.count > 0 && field_type.base.as_ref() != "char" {
                        FieldModel::Array
                    } else {
                        FieldModel::Value
                    };

                    let mut decoder = match model {
                        FieldModel::Value | FieldModel::Array => {
                            FieldDecoder::from_field(&field_type, properties)
                        }
                        FieldModel::Vector(_) | FieldModel::ValueVector(_) => {
                            FieldDecoder::Unsigned32
                        }
                        FieldModel::Pointer(_) => FieldDecoder::Boolean,
                    };

                    if ser_name == "CCSGameModeRules" || var_name == "m_pGameModeRules" {
                        decoder = FieldDecoder::CCSGameModeRules;
                    }

                    let field = Field {
                        var_name: var_name.into(),
                        send_node,
                        field_type,
                        model,
                        decoder,
                    };
                    fields.push(field.into());
                }
                serializer.fields.push(Rc::clone(&fields[i]));
            }
            serializers.insert(ser_name.into(), serializer.into());
        }
        Ok(())
    }

    fn dem_class_info(&mut self, class_info: CDemoClassInfo) -> Result<(), ParserError> {
        for class in class_info.classes {
            let class_id = class.class_id();
            let network_name = class.network_name();
            let serializer = self
                .context
                .serializers
                .get(network_name)
                .ok_or_else(|| ClassError::SerializerNotFound(network_name.to_string()))?
                .clone();
            let class = Class::new(class_id, network_name.into(), serializer);
            #[cfg(feature = "entity-field-selection")]
            let class = if !self.field_selection.is_empty() {
                let mut class = class;
                let mut name = String::new();
                let mut selected: Vec<bool> = class
                    .serializer
                    .fields
                    .iter()
                    .map(|field| {
                        name.clear();
                        field.append_name(&mut name);
                        let has_children = !matches!(field.model, FieldModel::Value);
                        self.field_selection
                            .iter()
                            .any(|select| select(network_name, &name, has_children))
                    })
                    .collect();
                if !selected.iter().any(|&keep| keep) {
                    selected.clear();
                }
                class.selected = Some(selected.into_boxed_slice());
                class
            } else {
                class
            };
            let class = Rc::new(class);

            self.context.classes.classes_vec.push(class.clone());
            self.context
                .classes
                .classes_by_name
                .insert(network_name.into(), class);
        }
        Ok(())
    }

    fn dem_packet(&mut self, data: &[u8]) -> Result<(), ParserError> {
        let mut reader = SliceReader::new(data);
        // Callbacks borrow each payload only until the next message.
        let mut msg_buf = std::mem::take(&mut self.packet_buffer);
        while let Some(id) = reader.read_packet_message_into(&mut msg_buf)? {
            let msg_type = id as i32;
            try_observers!(
                self,
                RAW_PACKET_MESSAGE,
                on_raw_packet_message(&self.context, id, &msg_buf)
            )?;

            // Game-specific message IDs overlap between games, so they are
            // only dispatched for the game named by the server info.
            match self.context.game {
                #[cfg(feature = "dota")]
                Some(Game::Dota) => {
                    if let Ok(msg) = EDotaUserMessages::try_from(msg_type) {
                        self.on_dota_user_message(msg, &msg_buf)?;
                        continue;
                    }
                }
                #[cfg(feature = "deadlock")]
                Some(Game::Deadlock) => {
                    if let Ok(msg) = CitadelUserMessageIds::try_from(msg_type) {
                        self.on_citadel_user_message(msg, &msg_buf)?;
                        continue;
                    } else if let Ok(msg) = ECitadelGameEvents::try_from(msg_type) {
                        self.on_citadel_game_event(msg, &msg_buf)?;
                        continue;
                    }
                }
                #[cfg(feature = "cs2")]
                Some(Game::CS2) => {
                    if let Ok(msg) = ECstrike15UserMessages::try_from(msg_type) {
                        self.on_cs2_user_message(msg, &msg_buf)?;
                        continue;
                    } else if let Ok(msg) = ECsgoGameEvents::try_from(msg_type) {
                        self.on_cs2_game_event(msg, &msg_buf)?;
                        continue;
                    }
                }
                _ => {}
            }

            if let Ok(msg) = SvcMessages::try_from(msg_type) {
                self.on_svc_message(msg, &msg_buf)?;
            } else if let Ok(msg) = EBaseUserMessages::try_from(msg_type) {
                self.on_base_user_message(msg, &msg_buf)?;
            } else if let Ok(msg) = EBaseGameEvents::try_from(msg_type) {
                self.on_base_game_event(msg, &msg_buf)?;
            } else if let Ok(msg) = NetMessages::try_from(msg_type) {
                self.on_net_message(msg, &msg_buf)?;
            }
        }

        self.packet_buffer = msg_buf;
        Ok(())
    }

    fn dem_full_packet(&mut self, payload: &[u8]) -> Result<(), ParserError> {
        let inspect_snapshot = self.anyone_interested(Interests::FULL_PACKET_SNAPSHOTS)
            && self
                .observers
                .iter()
                .zip(&self.observer_masks)
                .any(|(observer, mask)| {
                    mask.contains(Interests::FULL_PACKET_SNAPSHOTS)
                        && observer.wants_full_packet_snapshot(&self.context)
                });
        let restore = inspect_snapshot || self.skip_deltas;
        if restore || self.context.last_full_packet_tick == u32::MAX {
            let full_packet = CDemoFullPacket::decode(payload)?;
            if restore {
                self.context.entities = Default::default();
                self.context.baselines.states.clear();
            }
            if let Some(string_tables) = full_packet.string_table {
                self.dem_string_tables(string_tables)?;
            }
            if let Some(packet) = full_packet.packet {
                self.dem_packet(packet.data())?;
            }
        }

        self.context.last_full_packet_tick = self.context.tick;

        Ok(())
    }

    fn dem_string_tables(&mut self, msg: CDemoStringTables) -> Result<(), ParserError> {
        for table in msg.tables {
            let is_baseline = table.table_name() == "instancebaseline";
            let x = self
                .context
                .string_tables
                .get_by_name_mut(table.table_name())?;

            x.items
                .resize_with(table.items.len(), StringTableRow::default);
            for (i, (row, item)) in x.items.iter_mut().zip(table.items).enumerate() {
                row.index = i as i32;
                row.key = item.str.unwrap_or_default();
                row.value = item.data.map(Rc::new);
                if is_baseline {
                    let baseline = row
                        .value
                        .clone()
                        .ok_or_else(|| StringTableError::BaselineValueMissing(row.key.clone()))?;
                    self.context
                        .baselines
                        .add_baseline(row.key.parse().unwrap_or(-1), baseline);
                }
            }
        }

        Ok(())
    }

    fn dem_stop(&mut self) -> Result<(), ParserError> {
        self.on_stop()?;
        Ok(())
    }
}
