#[cfg(feature = "entity-field-updates")]
use crate::entity::field::FieldValue;
use crate::entity::field::{Decode, FieldPath, FieldState, Serializer};
use crate::stream::field_path::{FieldOp, FieldPathCodec};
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
            serializer.get_decoder(fp).decode(reader)
        });
    }

    #[cfg(feature = "entity-field-updates")]
    pub(crate) fn read_fields_with(
        &mut self,
        reader: &mut SliceReader,
        serializer: &Serializer,
        state: &mut FieldState,
        mut on_write: impl FnMut(&FieldPath, &FieldState, &FieldValue),
    ) {
        let count = self.read_paths(reader);
        for path in &self.paths_buf[..count] {
            let value = serializer.get_decoder(path).decode(reader);
            on_write(path, state, &value);
            state.set(path, value);
        }
    }

    #[inline(always)]
    pub(crate) fn read_paths(&mut self, reader: &mut SliceReader) -> usize {
        let mut i = 0;
        let mut fp = FieldPath::default();
        // read_op refills the lookahead before decoding each path operation.
        loop {
            match self.codec.read_op(reader) {
                FieldOp::FieldPathEncodeFinish => break,
                FieldOp::PlusOne => fp.inc_curr(1),
                FieldOp::PlusTwo => fp.inc_curr(2),
                FieldOp::PlusThree => fp.inc_curr(3),
                FieldOp::PlusFour => fp.inc_curr(4),
                op => op.execute(reader, &mut fp),
            }
            self.paths_buf[i] = fp;
            i += 1;
        }
        i
    }
}
