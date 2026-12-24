use crate::error::ParserError;

/// The three `CSVCMsg_PacketEntities` fields the entity decoder reads.
///
/// The bytes stay in the packet buffer. Prost would copy `entity_data` and
/// `serialized_entities` into new vectors on every packet.
pub(crate) struct PacketEntities<'a> {
    pub(crate) updated_entries: i32,
    pub(crate) entity_data: &'a [u8],
    pub(crate) serialized_entities: &'a [u8],
}

impl<'a> PacketEntities<'a> {
    /// Creates and updates each have one length. Deletes have none.
    #[inline]
    pub(crate) fn next_field_bits(
        lengths: &mut Option<&[u8]>,
        cmd: u32,
    ) -> Result<Option<usize>, ParserError> {
        if cmd & 1 == 0 {
            if let Some(input) = lengths {
                return Ok(Some(
                    source2_demo_protobufs::prost::encoding::decode_varint(input)? as usize,
                ));
            }
        }
        Ok(None)
    }

    pub(crate) fn parse(mut buf: &'a [u8]) -> Result<Self, ParserError> {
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
