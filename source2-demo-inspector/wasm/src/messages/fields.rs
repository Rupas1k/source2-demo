use prost_reflect::{DynamicMessage, Kind, Value};
use serde::Serialize;

#[derive(Serialize)]
pub struct Field {
    name: String,
    kind: String,
    value: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    children: Vec<Field>,
}

impl Field {
    fn blank(name: String, kind: String) -> Self {
        Self {
            name,
            kind,
            value: String::new(),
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
}

/// Decoded protobuf fields. Unknown fields stay as a byte length.
pub fn fields_in(message: &DynamicMessage) -> Vec<Field> {
    let mut rows: Vec<_> = message
        .fields()
        .map(|(field, value)| row_from_value(field.name().to_owned(), &field.kind(), value))
        .collect();
    push_unknown(&mut rows, message);
    rows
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
            row.children = fields_in(v);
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

fn push_unknown(rows: &mut Vec<Field>, message: &DynamicMessage) {
    for unknown in message.unknown_fields() {
        rows.push(Field::bytes(
            &format!("Unknown field {}", unknown.number()),
            unknown.encoded_len(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    use source2_demo::metadata::MessageSchema;
    use source2_demo::proto::CMsgPlayerInfo;

    #[test]
    fn player_info_keeps_decoded_values() {
        let mut info = CMsgPlayerInfo::default();
        info.name = Some("SourceTV".into());
        info.userid = Some(3);
        let mut bytes = info.encode_to_vec();
        bytes.extend_from_slice(&[0xa0, 0x06, 0x01]);
        let schema = MessageSchema::new("").unwrap();
        let message =
            DynamicMessage::decode(schema.message("CMsgPlayerInfo").unwrap(), bytes.as_slice())
                .unwrap();
        let fields = fields_in(&message);
        assert_eq!(
            fields
                .iter()
                .find(|field| field.name == "name")
                .unwrap()
                .value,
            "SourceTV"
        );
        assert_eq!(
            fields
                .iter()
                .find(|field| field.name == "userid")
                .unwrap()
                .value,
            "3"
        );
        assert_eq!(
            fields
                .iter()
                .find(|field| field.name == "Unknown field 100")
                .unwrap()
                .value,
            "3 bytes"
        );
    }
}
