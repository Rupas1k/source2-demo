use prost_reflect::{DynamicMessage, FieldDescriptor, Kind, ReflectMessage, Value};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Serialize)]
pub struct Field {
    name: String,
    kind: String,
    value: String,
    /// Start of this field's tag in the payload passed to [`fields_in`].
    #[serde(skip_serializing_if = "Option::is_none")]
    offset: Option<usize>,
    /// Number of bytes from the tag through the end of the value.
    #[serde(skip_serializing_if = "Option::is_none")]
    length: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    children: Vec<Field>,
}

impl Field {
    fn blank(name: String, kind: String) -> Self {
        Self {
            name,
            kind,
            value: String::new(),
            offset: None,
            length: None,
            children: Vec::new(),
        }
    }

    pub fn text(name: &str, kind: &str, value: String) -> Self {
        Self {
            value,
            ..Self::blank(name.into(), kind.into())
        }
    }

    pub fn group(name: &str, children: Vec<Self>) -> Self {
        Self {
            children,
            ..Self::blank(name.into(), "message".into())
        }
    }

    pub fn bytes(name: &str, len: usize) -> Self {
        Self::text(name, "bytes", format!("{len} bytes"))
    }

    pub(crate) fn at(mut self, start: usize, end: usize) -> Self {
        self.offset = Some(start);
        self.length = Some(end.saturating_sub(start));
        self
    }
}

struct Occurrence {
    number: u32,
    wire_type: u32,
    start: usize,
    end: usize,
    value_start: usize,
}

/// Protobuf fields for `message`, with byte spans into `buf` when the wire
/// format matches the decoded value. A span starts at the field tag.
pub fn fields_in(message: &DynamicMessage, buf: &[u8]) -> Vec<Field> {
    fields_at(message, buf, 0)
}

fn fields_at(message: &DynamicMessage, buf: &[u8], base: usize) -> Vec<Field> {
    let scanned = scan(buf);
    let wires = scanned.as_deref().unwrap_or(&[]);
    let mut rows: Vec<_> = message
        .fields()
        .map(|(field, value)| from_field(&field, value, buf, base, wires, scanned.is_some()))
        .collect();
    match &scanned {
        Some(wires) => push_unknown(&mut rows, message, wires, base),
        None => push_unknown_unspanned(&mut rows, message),
    }
    rows
}

fn from_field(
    field: &FieldDescriptor,
    value: &Value,
    buf: &[u8],
    base: usize,
    wires: &[Occurrence],
    spans: bool,
) -> Field {
    let kind = field.kind();
    let mut row = row_from_value(field.name().to_owned(), &kind, value);
    if !spans || field.is_group() {
        return row;
    }
    let number = field.number();
    match value {
        Value::Message(nested) => {
            if let Some(occ) = last(wires, number, 2) {
                let slice = &buf[occ.value_start..occ.end];
                row.children = fields_at(nested, slice, base + occ.value_start);
                row = row.at(base + occ.start, base + occ.end);
            }
        }
        Value::List(list) => {
            if let Some(children) = list_children(&kind, list, buf, base, wires, number) {
                row.children = children;
                let owned = wires.iter().filter(|wire| wire.number == number);
                if let Some(only) = single(owned) {
                    row = row.at(base + only.start, base + only.end);
                }
            }
        }
        Value::Map(map) => {
            if let Some(children) = map_children(field, map, buf, base, wires, number) {
                row.children = children;
                let owned = wires.iter().filter(|wire| wire.number == number);
                if let Some(only) = single(owned) {
                    row = row.at(base + only.start, base + only.end);
                }
            }
        }
        _ => {
            if let Some(wire_type) = scalar_wire(&kind) {
                if let Some(occ) = last(wires, number, wire_type) {
                    row = row.at(base + occ.start, base + occ.end);
                }
            }
        }
    }
    row
}

fn list_children(
    kind: &Kind,
    list: &[Value],
    buf: &[u8],
    base: usize,
    wires: &[Occurrence],
    number: u32,
) -> Option<Vec<Field>> {
    let occs: Vec<_> = wires.iter().filter(|wire| wire.number == number).collect();
    if occs.len() == 1 && occs[0].wire_type == 2 && scalar_wire(kind).is_some_and(|wire| wire != 2)
    {
        let origin = base + occs[0].value_start;
        let value = &buf[occs[0].value_start..occs[0].end];
        let spans = element_spans(kind, value)?;
        if spans.len() != list.len() {
            return None;
        }
        return Some(
            list.iter()
                .zip(spans)
                .enumerate()
                .map(|(index, (item, (start, end)))| {
                    row_from_value(index.to_string(), kind, item).at(origin + start, origin + end)
                })
                .collect(),
        );
    }
    if occs.len() != list.len() {
        return None;
    }
    Some(
        list.iter()
            .zip(occs)
            .enumerate()
            .map(|(index, (item, occ))| {
                let mut child = row_from_value(index.to_string(), kind, item);
                if let Value::Message(nested) = item {
                    let slice = &buf[occ.value_start..occ.end];
                    child.children = fields_at(nested, slice, base + occ.value_start);
                }
                child.at(base + occ.start, base + occ.end)
            })
            .collect(),
    )
}

fn map_children(
    field: &FieldDescriptor,
    map: &HashMap<prost_reflect::MapKey, Value>,
    buf: &[u8],
    base: usize,
    wires: &[Occurrence],
    number: u32,
) -> Option<Vec<Field>> {
    let Kind::Message(entry) = field.kind() else {
        return None;
    };
    let occs: Vec<_> = wires
        .iter()
        .filter(|wire| wire.number == number && wire.wire_type == 2)
        .collect();
    if occs.len() != map.len() {
        return None;
    }
    let value_field = entry.map_entry_value_field();
    let mut children = Vec::with_capacity(occs.len());
    for occ in occs {
        let slice = &buf[occ.value_start..occ.end];
        let decoded = DynamicMessage::decode(entry.clone(), slice).ok()?;
        let name = decoded
            .get_field_by_number(1)
            .map(|key| format!("{key:?}"))
            .unwrap_or_else(|| "?".into());
        let Some(item) = decoded.get_field_by_number(value_field.number()) else {
            return None;
        };
        children.push(
            row_from_value(name, &value_field.kind(), item.as_ref())
                .at(base + occ.start, base + occ.end),
        );
    }
    children.sort_by(|a, b| a.name.cmp(&b.name));
    Some(children)
}

fn row_from_value(name: String, kind: &Kind, value: &Value) -> Field {
    let label = match kind {
        Kind::Message(msg) => msg.name().to_owned(),
        Kind::Enum(en) => en.name().to_owned(),
        primitive => format!("{primitive:?}").to_lowercase(),
    };
    let mut row = Field::blank(name, label);
    row.value = match value {
        Value::Bool(v) => v.to_string(),
        Value::I32(v) => v.to_string(),
        Value::I64(v) => v.to_string(),
        Value::U32(v) => v.to_string(),
        Value::U64(v) => v.to_string(),
        Value::F32(v) => v.to_string(),
        Value::F64(v) => v.to_string(),
        Value::String(v) => v.clone(),
        Value::EnumNumber(v) => {
            if let Kind::Enum(en) = kind {
                if let Some(item) = en.get_value(*v) {
                    return Field {
                        value: format!("{} ({v})", item.name()),
                        ..row
                    };
                }
            }
            v.to_string()
        }
        Value::Bytes(v) => format!("{} bytes", v.len()),
        Value::Message(v) => {
            row.children = fields_display(v);
            String::new()
        }
        Value::List(list) => {
            row.children = list
                .iter()
                .enumerate()
                .map(|(index, item)| row_from_value(index.to_string(), kind, item))
                .collect();
            format!("{} items", list.len())
        }
        Value::Map(map) => {
            if let Kind::Message(entry) = kind {
                let value_kind = entry.map_entry_value_field().kind();
                row.children = map
                    .iter()
                    .map(|(key, item)| row_from_value(format!("{key:?}"), &value_kind, item))
                    .collect();
                row.children.sort_by(|a, b| a.name.cmp(&b.name));
            }
            format!("{} items", map.len())
        }
    };
    row
}

fn fields_display(message: &DynamicMessage) -> Vec<Field> {
    let mut rows: Vec<_> = message
        .fields()
        .map(|(field, value)| row_from_value(field.name().to_owned(), &field.kind(), value))
        .collect();
    push_unknown_unspanned(&mut rows, message);
    rows
}

fn push_unknown(
    rows: &mut Vec<Field>,
    message: &DynamicMessage,
    wires: &[Occurrence],
    base: usize,
) {
    let known: HashSet<u32> = message
        .descriptor()
        .fields()
        .map(|field| field.number())
        .collect();
    let mut counts = HashMap::<u32, usize>::new();
    for wire in wires.iter().filter(|wire| !known.contains(&wire.number)) {
        let count = counts.entry(wire.number).or_insert(0);
        *count += 1;
        let name = if *count == 1 {
            format!("Unknown field {}", wire.number)
        } else {
            format!("Unknown field {} ({count})", wire.number)
        };
        let start = base + wire.start;
        let end = base + wire.end;
        rows.push(Field::bytes(&name, end - start).at(start, end));
    }
}

fn push_unknown_unspanned(rows: &mut Vec<Field>, message: &DynamicMessage) {
    for unknown in message.unknown_fields() {
        rows.push(Field::bytes(
            &format!("Unknown field {}", unknown.number()),
            unknown.encoded_len(),
        ));
    }
}

fn last(wires: &[Occurrence], number: u32, wire_type: u32) -> Option<&Occurrence> {
    wires
        .iter()
        .rev()
        .find(|wire| wire.number == number && wire.wire_type == wire_type)
}

fn single<'a>(mut wires: impl Iterator<Item = &'a Occurrence>) -> Option<&'a Occurrence> {
    let first = wires.next()?;
    wires.next().is_none().then_some(first)
}

fn scalar_wire(kind: &Kind) -> Option<u32> {
    match kind {
        Kind::Double | Kind::Fixed64 | Kind::Sfixed64 => Some(1),
        Kind::String | Kind::Bytes | Kind::Message(_) => Some(2),
        Kind::Float | Kind::Fixed32 | Kind::Sfixed32 => Some(5),
        Kind::Int32
        | Kind::Int64
        | Kind::Uint32
        | Kind::Uint64
        | Kind::Sint32
        | Kind::Sint64
        | Kind::Bool
        | Kind::Enum(_) => Some(0),
    }
}

fn element_spans(kind: &Kind, value: &[u8]) -> Option<Vec<(usize, usize)>> {
    if let Some(width) = match kind {
        Kind::Float | Kind::Fixed32 | Kind::Sfixed32 => Some(4),
        Kind::Double | Kind::Fixed64 | Kind::Sfixed64 => Some(8),
        _ => None,
    } {
        if value.len() % width != 0 {
            return None;
        }
        return Some(
            (0..value.len())
                .step_by(width)
                .map(|start| (start, start + width))
                .collect(),
        );
    }
    if !matches!(scalar_wire(kind), Some(0)) {
        return None;
    }
    let mut spans = Vec::new();
    let mut at = 0;
    while at < value.len() {
        let (_, next) = read_varint(value, at)?;
        spans.push((at, next));
        at = next;
    }
    Some(spans)
}

fn scan(buf: &[u8]) -> Option<Vec<Occurrence>> {
    let mut at = 0;
    let mut wires = Vec::new();
    while at < buf.len() {
        let start = at;
        let (tag, next) = read_varint(buf, at)?;
        let number = u32::try_from(tag >> 3).ok()?;
        if number == 0 {
            return None;
        }
        let wire_type = u32::try_from(tag & 7).ok()?;
        let (value_start, end) = match wire_type {
            0 => {
                let (_, end) = read_varint(buf, next)?;
                (next, end)
            }
            1 => (next, next.checked_add(8).filter(|end| *end <= buf.len())?),
            5 => (next, next.checked_add(4).filter(|end| *end <= buf.len())?),
            2 => {
                let (len, value_start) = read_varint(buf, next)?;
                let len = usize::try_from(len).ok()?;
                let end = value_start
                    .checked_add(len)
                    .filter(|end| *end <= buf.len())?;
                (value_start, end)
            }
            _ => return None,
        };
        wires.push(Occurrence {
            number,
            wire_type,
            start,
            end,
            value_start,
        });
        at = end;
    }
    Some(wires)
}

fn read_varint(buf: &[u8], mut at: usize) -> Option<(u64, usize)> {
    let mut value = 0u64;
    let mut shift = 0;
    loop {
        if at >= buf.len() || shift >= 64 {
            return None;
        }
        let byte = buf[at];
        at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some((value, at));
        }
        shift += 7;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    use source2_demo::metadata::MessageSchema;
    use source2_demo::proto::CMsgPlayerInfo;

    #[test]
    fn scans_a_length_delimited_field() {
        let wires = scan(&[0x0a, 0x02, b'h', b'i']).unwrap();
        assert_eq!(wires.len(), 1);
        assert_eq!(wires[0].number, 1);
        assert_eq!(
            (wires[0].start, wires[0].value_start, wires[0].end),
            (0, 2, 4)
        );
    }

    #[test]
    fn splits_packed_varints() {
        assert_eq!(
            element_spans(&Kind::Uint32, &[0x96, 0x01, 0x02]).unwrap(),
            vec![(0, 2), (2, 3)]
        );
    }

    #[test]
    fn player_info_fields_point_at_their_bytes() {
        let mut info = CMsgPlayerInfo::default();
        info.name = Some("SourceTV".into());
        info.userid = Some(3);
        let mut bytes = info.encode_to_vec();
        let schema = MessageSchema::new("").unwrap();
        let descriptor = schema.message("CMsgPlayerInfo").unwrap();
        let message = DynamicMessage::decode(descriptor, bytes.as_slice()).unwrap();
        let fields = fields_in(&message, &bytes);
        let name = fields.iter().find(|field| field.name == "name").unwrap();
        assert_eq!(name.value, "SourceTV");
        let start = name.offset.unwrap();
        let end = start + name.length.unwrap();
        assert_eq!(&bytes[start..end], &bytes[..end]);
        assert!(bytes[start..end]
            .windows(8)
            .any(|window| window == b"SourceTV"));

        let user = fields.iter().find(|field| field.name == "userid").unwrap();
        assert_eq!(user.value, "3");
        assert_eq!(user.offset, Some(end));

        let unknown_at = bytes.len();
        bytes.extend_from_slice(&[0xa0, 0x06, 0x01]);
        let message =
            DynamicMessage::decode(schema.message("CMsgPlayerInfo").unwrap(), bytes.as_slice())
                .unwrap();
        let fields = fields_in(&message, &bytes);
        let unknown = fields
            .iter()
            .find(|field| field.name == "Unknown field 100")
            .unwrap();
        assert_eq!(unknown.offset, Some(unknown_at));
        assert_eq!(unknown.length, Some(3));
        assert_eq!(unknown.value, "3 bytes");
    }

    #[test]
    fn a_truncated_buffer_keeps_the_decoded_fields() {
        let mut info = CMsgPlayerInfo::default();
        info.name = Some("SourceTV".into());
        let bytes = info.encode_to_vec();
        let schema = MessageSchema::new("").unwrap();
        let message =
            DynamicMessage::decode(schema.message("CMsgPlayerInfo").unwrap(), bytes.as_slice())
                .unwrap();
        let fields = fields_in(&message, &[0xff]);
        let name = fields.iter().find(|field| field.name == "name").unwrap();
        assert_eq!(name.value, "SourceTV");
        assert_eq!(name.offset, None);
    }
}
