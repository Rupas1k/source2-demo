use crate::{MessageInspector, ReplayActivityIndex, ReplaySession};
use source2_demo::reader::Command;
use std::cell::OnceCell;
use std::ops::Deref;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[derive(Clone)]
pub(crate) struct ReplayBytes(Rc<ReplayData>);

struct ReplayData {
    bytes: Vec<u8>,
    commands: OnceCell<Rc<Vec<Command>>>,
}

impl ReplayBytes {
    pub(crate) fn commands(&self) -> Result<&Rc<Vec<Command>>, source2_demo::error::ParserError> {
        if let Some(commands) = self.0.commands.get() {
            return Ok(commands);
        }
        let commands = source2_demo::reader::commands(self)?;
        Ok(self.0.commands.get_or_init(|| Rc::new(commands)))
    }
}

impl From<Vec<u8>> for ReplayBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self(Rc::new(ReplayData {
            bytes,
            commands: OnceCell::new(),
        }))
    }
}

impl AsRef<[u8]> for ReplayBytes {
    fn as_ref(&self) -> &[u8] {
        self.0.bytes.as_slice()
    }
}

impl Deref for ReplayBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.as_ref()
    }
}

#[wasm_bindgen]
pub struct ReplayInput {
    bytes: Vec<u8>,
    size: usize,
}

#[wasm_bindgen]
impl ReplayInput {
    #[wasm_bindgen(constructor)]
    pub fn new(size: usize) -> Result<Self, JsError> {
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|error| JsError::new(&error.to_string()))?;
        Ok(Self { bytes, size })
    }

    pub fn append(&mut self, chunk: &[u8]) -> Result<(), JsError> {
        if chunk.len() > self.size - self.bytes.len() {
            return Err(JsError::new("Replay data exceeds its expected size."));
        }
        self.bytes.extend_from_slice(chunk);
        Ok(())
    }

    #[wasm_bindgen(js_name = "intoSession")]
    pub fn into_session(self) -> Result<ReplaySession, JsError> {
        ReplaySession::from_bytes(self.finish()?)
    }

    #[wasm_bindgen(js_name = "intoMessages")]
    pub fn into_messages(self) -> Result<MessageInspector, JsError> {
        MessageInspector::from_bytes(self.finish()?)
    }

    #[wasm_bindgen(js_name = "intoActivity")]
    pub fn into_activity(self) -> Result<ReplayActivityIndex, JsError> {
        ReplayActivityIndex::new(self.finish()?)
    }
}

impl ReplayInput {
    fn finish(self) -> Result<Vec<u8>, JsError> {
        if self.bytes.len() != self.size {
            return Err(JsError::new("Replay data is incomplete."));
        }
        Ok(self.bytes)
    }
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "{ read(offset: number, target: Uint8Array): number }")]
    pub type ReplaySource;

    #[wasm_bindgen(method, structural, catch)]
    fn read(this: &ReplaySource, offset: usize, target: &mut [u8]) -> Result<usize, JsValue>;
}

pub(crate) enum ReplayFile {
    Bytes(ReplayBytes),
    Worker { source: ReplaySource, size: usize },
}

impl ReplayFile {
    pub(crate) fn reader(&self) -> ReplayReader<'_> {
        let size = match self {
            Self::Bytes(bytes) => bytes.len(),
            Self::Worker { size, .. } => *size,
        };
        ReplayReader {
            file: self,
            size,
            offset: 0,
        }
    }

    pub(crate) fn payload(
        &self,
        command: &source2_demo::reader::Command,
    ) -> Result<std::borrow::Cow<'_, [u8]>, source2_demo::error::ParserError> {
        match self {
            Self::Bytes(bytes) => command.payload(bytes),
            Self::Worker { .. } => command
                .read_payload(self.reader())
                .map(std::borrow::Cow::Owned),
        }
    }

    /// Payload bytes as stored in the replay, without Snappy decompression.
    pub(crate) fn stored(
        &self,
        command: &source2_demo::reader::Command,
    ) -> Result<Vec<u8>, source2_demo::error::ParserError> {
        match self {
            Self::Bytes(bytes) => bytes
                .get(command.range.clone())
                .map(|data| data.to_vec())
                .ok_or(source2_demo::error::ParserError::InvalidFrame(
                    "command range outside replay",
                )),
            Self::Worker { .. } => {
                use std::io::{Read, Seek, SeekFrom};
                let mut reader = self.reader();
                reader.seek(SeekFrom::Start(command.range.start as u64))?;
                let mut data = vec![0; command.range.len()];
                reader.read_exact(&mut data)?;
                Ok(data)
            }
        }
    }
}

pub(crate) struct ReplayReader<'a> {
    file: &'a ReplayFile,
    size: usize,
    offset: usize,
}

impl std::io::Read for ReplayReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let len = buffer.len().min(self.size.saturating_sub(self.offset));
        if len == 0 {
            return Ok(0);
        }
        let n = match self.file {
            ReplayFile::Bytes(bytes) => {
                buffer[..len].copy_from_slice(&bytes[self.offset..self.offset + len]);
                len
            }
            ReplayFile::Worker { source, .. } => source
                .read(self.offset, &mut buffer[..len])
                .map_err(|_| std::io::Error::other("Could not read replay file"))?,
        };
        if n > len {
            return Err(std::io::Error::other("Invalid replay read size"));
        }
        self.offset += n;
        Ok(n)
    }
}

impl std::io::Seek for ReplayReader<'_> {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        use std::io::SeekFrom;
        let offset = match pos {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => (self.offset as u64).checked_add_signed(n),
            SeekFrom::End(n) => (self.size as u64).checked_add_signed(n),
        };
        self.offset = offset
            .and_then(|n| n.try_into().ok())
            .ok_or_else(|| std::io::Error::other("Invalid replay offset"))?;
        Ok(self.offset as u64)
    }
}
