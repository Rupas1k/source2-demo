//! Binary framing, bit streams and field paths shared by parsing and rewriting.

pub(crate) mod copy;
pub(crate) mod field_path;
pub(crate) mod reader;
/// Bitstream encoding utilities used by demo rewriting.
pub(crate) mod writer;
