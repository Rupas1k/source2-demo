pub(crate) mod field;
mod framing;
mod msg;
mod seekable;
mod slice;

pub(crate) use super::bits::BitsReader;
pub(crate) use super::field_path::FieldPathCodec;
pub(crate) use super::msg::{MessageReader, ReplayInfoReader};

#[doc(hidden)]
pub use seekable::SeekableReader;
#[doc(hidden)]
pub use slice::SliceReader;

pub(crate) use field::*;

pub(crate) use framing::FullPacketIndex;
pub use framing::{
    commands, commands_from_reader, packet_data, packet_message_ids, packet_messages, Command,
    PacketMessage,
};
pub(crate) use msg::{read_raw_command, RawDemoMessage};
