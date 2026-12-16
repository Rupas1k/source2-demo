mod changes;
mod events;
pub(crate) mod field_source;
mod fields;

use crate::input::{ReplayBytes, ReplayFile, ReplaySource};
use prost::Message;
use prost_reflect::DynamicMessage;
use serde::Serialize;
use source2_demo::metadata::{MessageFamily, MessageSchema};
use source2_demo::proto::CDemoFileHeader;
use source2_demo::reader::{packet_data, packet_messages, Command, RawPacketMessage};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;
use wasm_bindgen::prelude::*;

#[derive(Serialize)]
struct Entry<'a> {
    command: usize,
    child: Option<usize>,
    id: u32,
    tick: i32,
    name: &'a str,
}

#[derive(Default)]
struct SearchIndex {
    packet_ids: Vec<u32>,
    packet_ends: Vec<usize>,
}

impl SearchIndex {
    fn packets(&self) -> impl Iterator<Item = &[u32]> {
        let mut start = 0;
        self.packet_ends.iter().map(move |&end| {
            let ids = &self.packet_ids[start..end];
            start = end;
            ids
        })
    }
}

#[wasm_bindgen]
pub struct MessageInspector {
    file: ReplayFile,
    commands: Rc<Vec<Command>>,
    by_tick: std::collections::BTreeMap<i32, Vec<usize>>,
    schema: MessageSchema,
    packets: HashMap<usize, Vec<RawPacketMessage>>,
    payload_size: usize,
    fired_events: Option<Vec<events::FiredEvent>>,
    search_index: Option<SearchIndex>,
}

impl MessageInspector {
    pub(crate) fn new(file: ReplayBytes) -> Result<Self, String> {
        Self::open(ReplayFile::Bytes(file))
    }

    fn open(file: ReplayFile) -> Result<Self, String> {
        let commands = match &file {
            ReplayFile::Bytes(bytes) => bytes.commands().cloned(),
            ReplayFile::Worker { .. } => {
                source2_demo::reader::commands_from_reader(file.reader()).map(Rc::new)
            }
        }
        .map_err(|e| e.to_string())?;
        let header = commands
            .first()
            .filter(|c| c.id == 1)
            .and_then(|c| CDemoFileHeader::decode(file.payload(c).ok()?.as_ref()).ok());
        let schema = MessageSchema::new(header.as_ref().map_or("", |h| h.game_directory()))
            .map_err(|e| e.to_string())?;
        let mut by_tick = std::collections::BTreeMap::<i32, Vec<usize>>::new();
        for (ordinal, command) in commands.iter().enumerate() {
            by_tick
                .entry(command.tick.max(0))
                .or_default()
                .push(ordinal);
        }
        Ok(Self {
            by_tick,
            file,
            commands,
            schema,
            packets: HashMap::new(),
            payload_size: 0,
            search_index: None,
            fired_events: None,
        })
    }
}

#[wasm_bindgen]
impl MessageInspector {
    #[wasm_bindgen(js_name = "fromReader")]
    pub fn from_reader(size: usize, source: ReplaySource) -> Result<Self, JsError> {
        Self::open(ReplayFile::Worker { source, size }).map_err(|error| JsError::new(&error))
    }

    #[wasm_bindgen(js_name = "fromBytes")]
    pub fn from_bytes(bytes: Vec<u8>) -> Result<MessageInspector, JsError> {
        Self::new(bytes.into()).map_err(|error| JsError::new(&error))
    }

    #[wasm_bindgen(js_name = "commandActivity")]
    pub fn command_activity(&self) -> Vec<u32> {
        self.by_tick
            .iter()
            .flat_map(|(&tick, commands)| [tick as u32, commands.len() as u32])
            .collect()
    }

    #[wasm_bindgen(js_name = "commandEntries")]
    pub fn command_entries(&self) -> Result<String, JsError> {
        let rows: Vec<_> = self
            .commands
            .iter()
            .enumerate()
            .map(|(command, entry)| Entry {
                command,
                child: None,
                id: entry.id,
                tick: entry.tick.max(0),
                name: self.schema.name(MessageFamily::Command, entry.id),
            })
            .collect();
        Ok(serde_json::to_string(&rows)?)
    }

    pub fn entries(&mut self, tick: i32) -> Result<String, JsError> {
        self.packets.clear();
        let mut rows = Vec::new();
        for &command in self.by_tick.get(&tick.max(0)).into_iter().flatten() {
            let c = &self.commands[command];
            rows.push(Entry {
                command,
                child: None,
                id: c.id,
                tick,
                name: self.schema.name(MessageFamily::Command, c.id),
            });
            if !c.is_packet() {
                continue;
            }
            let payload = self.file.payload(c)?;
            let data = packet_data(c.id, &payload)?.unwrap_or_default();
            let messages = packet_messages(&data).collect::<Result<Vec<_>, _>>()?;
            for (child, m) in messages.iter().enumerate() {
                rows.push(Entry {
                    command,
                    child: Some(child),
                    id: m.id,
                    tick,
                    name: self.schema.name(MessageFamily::Packet, m.id),
                });
            }
            self.packets.insert(command, messages);
        }
        Ok(serde_json::to_string(&rows)?)
    }

    #[wasm_bindgen(js_name = "firedEvents")]
    pub fn fired_events(&mut self) -> Result<String, JsError> {
        if self.fired_events.is_none() {
            self.fired_events = Some(events::index(&self.file, &self.commands)?);
        }
        Ok(serde_json::to_string(&self.fired_events)?)
    }

    fn message_payload(
        &self,
        command: usize,
        child: Option<usize>,
    ) -> Result<(u32, std::borrow::Cow<'_, [u8]>), JsError> {
        let c = self
            .commands
            .get(command)
            .ok_or_else(|| JsError::new("Invalid demo command"))?;
        if let Some(i) = child {
            let m = self
                .packets
                .get(&command)
                .and_then(|p| p.get(i))
                .ok_or_else(|| JsError::new("Invalid packet message"))?;
            return Ok((m.id, std::borrow::Cow::Borrowed(m.payload.as_slice())));
        }
        Ok((c.id, self.file.payload(c)?))
    }

    #[wasm_bindgen(js_name = "commandIds")]
    pub fn command_ids(&self) -> Vec<u32> {
        self.commands.iter().map(|c| c.id).collect()
    }

    fn ensure_search_index(&mut self) -> Result<(), JsError> {
        if self.search_index.is_none() {
            let mut index = SearchIndex::default();
            for command in self.commands.iter() {
                if command.is_packet() {
                    let payload = self.file.payload(command)?;
                    let data = packet_data(command.id, &payload)?.unwrap_or_default();
                    for id in source2_demo::reader::packet_message_ids(&data) {
                        index.packet_ids.push(id?);
                    }
                }
                index.packet_ends.push(index.packet_ids.len());
            }
            self.search_index = Some(index);
        }
        Ok(())
    }

    #[wasm_bindgen(js_name = "typeOccurrences")]
    pub fn type_occurrences(&mut self, id: u32, packet: bool) -> Result<Vec<u32>, JsError> {
        let mut result = Vec::new();
        if packet {
            self.ensure_search_index()?;
            let index = self.search_index.as_ref().unwrap();
            for (ordinal, ids) in index.packets().enumerate() {
                for (child, &wire_id) in ids.iter().enumerate() {
                    if wire_id == id {
                        result.extend_from_slice(&[
                            self.commands[ordinal].tick.max(0) as u32,
                            ordinal as u32,
                            child as u32,
                        ]);
                    }
                }
            }
        } else {
            for (ordinal, command) in self.commands.iter().enumerate() {
                if command.id == id {
                    result.extend_from_slice(&[
                        command.tick.max(0) as u32,
                        ordinal as u32,
                        u32::MAX,
                    ]);
                }
            }
        }
        Ok(result)
    }

    pub fn search(&mut self, query: &str) -> Result<Vec<u32>, JsError> {
        self.ensure_search_index()?;
        let index = self.search_index.as_ref().unwrap();
        let query = query.to_lowercase();
        let id = query.parse::<u32>().ok();
        let mut matches = HashMap::new();
        let mut results = if query.is_empty() {
            Vec::with_capacity(4 * (self.commands.len() + index.packet_ids.len()))
        } else {
            Vec::new()
        };
        for (ordinal, (command, ids)) in self.commands.iter().zip(index.packets()).enumerate() {
            let mut emit = |child: u32, wire_id: u32| {
                let packet = child != u32::MAX;
                if query.is_empty()
                    || *matches.entry((packet, wire_id)).or_insert_with(|| {
                        id == Some(wire_id)
                            || self
                                .message_name(packet, wire_id)
                                .to_lowercase()
                                .contains(&query)
                    })
                {
                    results.extend_from_slice(&[
                        ordinal as u32,
                        child,
                        wire_id,
                        command.tick.max(0) as u32,
                    ]);
                }
            };
            emit(u32::MAX, command.id);
            for (child, &wire_id) in ids.iter().enumerate() {
                emit(child as u32, wire_id);
            }
        }
        Ok(results)
    }

    #[wasm_bindgen(js_name = "messageName")]
    pub fn message_name(&self, packet: bool, id: u32) -> String {
        let family = if packet {
            MessageFamily::Packet
        } else {
            MessageFamily::Command
        };
        self.schema.name(family, id).to_owned()
    }

    #[wasm_bindgen(js_name = "entityChanges")]
    pub fn entity_changes(&self, command: usize, child: usize) -> Result<String, JsError> {
        let changes =
            changes::changes(&self.file, command, child).map_err(|error| JsError::new(&error))?;
        Ok(serde_json::to_string(&changes)?)
    }

    #[wasm_bindgen(js_name = "stringTableChangeInfo")]
    pub fn string_table_change_info(
        &self,
        command: usize,
        child: usize,
    ) -> Result<String, JsError> {
        let table = changes::table_changes(&self.file, command, child)
            .map_err(|error| JsError::new(&error))?;
        Ok(serde_json::to_string(
            &(table.created || !table.rows.is_empty()).then_some((table.id, table.name)),
        )?)
    }

    #[wasm_bindgen(js_name = "stringTableChanges")]
    pub fn string_table_changes(
        &mut self,
        command: usize,
        child: usize,
    ) -> Result<String, JsError> {
        use fields::Field;

        let table = changes::table_changes(&self.file, command, child)
            .map_err(|error| JsError::new(&error))?;
        let rows = table
            .rows
            .iter()
            .map(|row| {
                let mut fields = vec![Field::text("str", "string", row.key().to_owned())];
                if let Some(value) = row.value() {
                    fields.push(Field::bytes("data", value.len()));
                }
                Field::group(&row.index().to_string(), fields)
            })
            .collect();
        let table = Field::group(
            "table",
            vec![
                Field::text("table_name", "string", table.name),
                Field::text("table_id", "int32", table.id.to_string()),
                Field::group("items", rows),
            ],
        );
        Ok(serde_json::to_string(&vec![table])?)
    }

    #[wasm_bindgen(js_name = "payloadSize")]
    pub fn payload_size(&self) -> usize {
        self.payload_size
    }

    /// Decompressed command payload, or the stored Snappy bytes when `stored` is set.
    /// Packet messages ignore `stored`: they are already the inner protobuf bytes.
    #[wasm_bindgen(js_name = "payloadBytes")]
    pub fn payload_bytes(
        &self,
        command: usize,
        child: Option<usize>,
        stored: bool,
    ) -> Result<Vec<u8>, JsError> {
        if stored && child.is_none() {
            let info = self
                .commands
                .get(command)
                .cloned()
                .ok_or_else(|| JsError::new("Invalid demo command"))?;
            if info.compressed {
                return Ok(self.file.stored(&info)?);
            }
        }
        Ok(self.message_payload(command, child)?.1.into_owned())
    }

    /// Where the shown payload lives in the replay.
    /// Packet messages omit the file range: it belongs to the outer command.
    #[wasm_bindgen(js_name = "payloadInfo")]
    pub fn payload_info(&self, command: usize, child: Option<usize>) -> Result<String, JsError> {
        if child.is_some() {
            let len = self.message_payload(command, child)?.1.len();
            return Ok(serde_json::to_string(&PayloadInfo {
                compressed: false,
                file_offset: None,
                stored_length: None,
                decompressed_length: len,
            })?);
        }
        let info = self
            .commands
            .get(command)
            .cloned()
            .ok_or_else(|| JsError::new("Invalid demo command"))?;
        let decompressed_length = if info.compressed {
            self.file.payload(&info)?.len()
        } else {
            info.range.len()
        };
        Ok(serde_json::to_string(&PayloadInfo {
            compressed: info.compressed,
            file_offset: Some(info.range.start),
            stored_length: Some(info.range.len()),
            decompressed_length,
        })?)
    }

    pub fn inspect(&mut self, command: usize, child: Option<usize>) -> Result<String, JsError> {
        let (rows, len) = {
            let (id, payload) = self.message_payload(command, child)?;
            let rows = match self.schema.descriptor(
                if child.is_none() {
                    MessageFamily::Command
                } else {
                    MessageFamily::Packet
                },
                id,
            ) {
                Some(desc) => match DynamicMessage::decode(desc, payload.as_ref()) {
                    Ok(message) => fields::fields_in(&message, payload.as_ref()),
                    Err(_) => {
                        vec![fields::Field::bytes("Undecoded payload", payload.len())
                            .at(0, payload.len())]
                    }
                },
                None => vec![fields::Field::bytes("Payload", payload.len()).at(0, payload.len())],
            };
            (rows, payload.len())
        };
        self.payload_size = len;
        Ok(serde_json::to_string(&rows)?)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PayloadInfo {
    compressed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_offset: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stored_length: Option<usize>,
    decompressed_length: usize,
}

pub(crate) fn userinfo_fields(bytes: &[u8]) -> Option<Vec<fields::Field>> {
    let descriptor = common_schema().message("CMsgPlayerInfo")?;
    let message = DynamicMessage::decode(descriptor, bytes).ok()?;
    Some(fields::fields_in(&message, bytes))
}

fn common_schema() -> &'static MessageSchema {
    static SCHEMA: OnceLock<MessageSchema> = OnceLock::new();
    SCHEMA.get_or_init(|| MessageSchema::new("").expect("embedded common protobuf descriptors"))
}
