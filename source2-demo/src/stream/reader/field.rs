#[cfg(any(feature = "entity-field-updates", feature = "entity-field-selection"))]
use crate::entity::field::FieldValue;
#[cfg(feature = "entity-field-selection")]
use crate::entity::field::Skip;
use crate::entity::field::{Decode, FieldPath, FieldState, Serializer};
#[cfg(feature = "entity-field-selection")]
use crate::stream::copy::bit_position;
use crate::stream::field_path::FieldPathCodec;
#[cfg(feature = "entity-field-selection")]
use crate::stream::reader::BitsReader;
use crate::stream::reader::SliceReader;
use crate::Class;

const PATHS_CAPACITY: usize = 16384;

pub(crate) struct FieldReader {
    codec: FieldPathCodec,
    pub(crate) paths_buf: Box<[FieldPath; PATHS_CAPACITY]>,
}

impl Default for FieldReader {
    fn default() -> Self {
        FieldReader {
            codec: FieldPathCodec::default(),
            paths_buf: vec![FieldPath::default(); PATHS_CAPACITY]
                .into_boxed_slice()
                .try_into()
                .unwrap(),
        }
    }
}

impl FieldReader {
    #[inline]
    pub(crate) fn read_fields(
        &mut self,
        reader: &mut SliceReader,
        serializer: &Serializer,
        state: &mut FieldState,
    ) {
        let count = self.read_paths(reader);
        state.set_fields(&self.paths_buf[..count], |fp| {
            let (decoder, vector_length) = serializer.get_decoder(fp);
            (decoder.decode(reader), vector_length)
        });
    }

    #[inline]
    pub(crate) fn read_class_fields(
        &mut self,
        reader: &mut SliceReader,
        class: &Class,
        state: &mut FieldState,
        _bits: Option<usize>,
    ) {
        #[cfg(feature = "entity-field-selection")]
        if class.selected.is_some() {
            return self.read_fields_with(reader, class, state, _bits, |_, _, _| {});
        }
        self.read_fields(reader, &class.serializer, state);
    }

    #[cfg(any(feature = "entity-field-updates", feature = "entity-field-selection"))]
    #[inline]
    pub(crate) fn read_fields_with(
        &mut self,
        reader: &mut SliceReader,
        class: &Class,
        state: &mut FieldState,
        _bits: Option<usize>,
        on_write: impl FnMut(&FieldPath, &mut Option<FieldValue>, &FieldValue),
    ) {
        let serializer = &class.serializer;
        #[cfg(feature = "entity-field-selection")]
        if let Some(roots) = &class.selected {
            let mut on_write = on_write;
            let end = _bits.map(|n| bit_position(reader) + n);
            if !roots.is_empty() || end.is_none() {
                let count = self.read_paths(reader);
                let paths = &self.paths_buf[..count];
                let selected = |fp: &FieldPath| {
                    !roots.is_empty() && roots[fp.path[0] as usize].retains(&fp.as_slice()[1..])
                };
                let last = if end.is_some() {
                    match paths {
                        [path] => usize::from(selected(path)),
                        _ => paths.iter().rposition(selected).map_or(0, |i| i + 1),
                    }
                } else {
                    count
                };
                for fp in &paths[..last] {
                    let (decoder, vector_length) = serializer.get_decoder(fp);
                    if selected(fp) {
                        state.set_fields_with(
                            std::slice::from_ref(fp),
                            |_| (decoder.decode(reader), vector_length),
                            &mut on_write,
                        );
                    } else {
                        decoder.skip(reader);
                    }
                }
            }
            if let Some(end) = end {
                reader.seek(end / 8);
                reader.skip_bits((end % 8) as u32);
            }
            return;
        }
        let count = self.read_paths(reader);
        state.set_fields_with(
            &self.paths_buf[..count],
            |fp| {
                let (decoder, vector_length) = serializer.get_decoder(fp);
                (decoder.decode(reader), vector_length)
            },
            on_write,
        );
    }

    #[inline(always)]
    pub(crate) fn read_paths(&mut self, reader: &mut SliceReader) -> usize {
        let mut i = 0;
        self.codec.read_paths(reader, |fp| {
            self.paths_buf[i] = fp;
            i += 1;
        });
        i
    }
}
