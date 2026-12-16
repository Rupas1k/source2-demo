#[cfg(feature = "entity-field-updates")]
use crate::entity::field::FieldValue;
use crate::entity::field::{Decode, FieldPath, FieldState, Serializer};
use crate::stream::field_path::FieldPathCodec;
use crate::stream::reader::SliceReader;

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

    #[cfg(feature = "entity-field-updates")]
    pub(crate) fn read_fields_with(
        &mut self,
        reader: &mut SliceReader,
        serializer: &Serializer,
        state: &mut FieldState,
        on_write: impl FnMut(&FieldPath, &mut Option<FieldValue>, &FieldValue),
    ) {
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
