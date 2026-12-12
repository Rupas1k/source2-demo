use crate::error::ParserError;
#[cfg(feature = "deadlock")]
use crate::proto::CMsgMatchMetaDataContents;
use crate::proto::{CDemoFileInfo, EDemoCommands};

#[doc(hidden)]
pub struct OuterMessage {
    pub msg_type: EDemoCommands,
    pub tick: u32,
    pub buf: Vec<u8>,
    pub compressed: bool,
}

#[doc(hidden)]
pub trait MessageReader {
    fn read_next_message(&mut self) -> Result<Option<OuterMessage>, ParserError>;
}

#[doc(hidden)]
pub trait ReplayInfoReader: MessageReader {
    fn read_replay_info(&mut self) -> Result<CDemoFileInfo, ParserError>;
    #[cfg(feature = "deadlock")]
    fn read_deadlock_match_details(&mut self) -> Result<CMsgMatchMetaDataContents, ParserError>;
}

#[doc(hidden)]
pub trait BitsReader {
    fn refill(&mut self);
    fn read_bits(&mut self, amount: u32) -> u32;
    fn read_bits_unchecked(&mut self, amount: u32) -> u32;
    fn read_bytes_into(&mut self, amount: u32, bytes: &mut Vec<u8>);
    fn read_bytes(&mut self, amount: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        self.read_bytes_into(amount, &mut bytes);
        bytes
    }
    fn read_bool(&mut self) -> bool;
    fn read_f32(&mut self) -> f32;
    fn read_var_u32(&mut self) -> u32;
    fn read_var_u64(&mut self) -> u64;
    fn read_var_i32(&mut self) -> i32;
    fn read_ubit_var(&mut self) -> u32;
    fn read_ubit_var_fp(&mut self) -> i32;
    fn read_ubit_var_fp_unchecked(&mut self) -> i32;
    fn read_normal(&mut self) -> f32;
    fn read_normal_vec3(&mut self) -> [f32; 3];
    fn read_u64_le(&mut self) -> u64;
    fn read_cstring(&mut self) -> String;
    fn read_coordinate(&mut self) -> f32;
    fn read_angle(&mut self, n: u32) -> f32;
    fn read_bits_as_bytes(&mut self, n: u32) -> Vec<u8>;
    fn remaining_bytes(&self) -> usize;
    fn position(&self) -> usize;
    fn seek(&mut self, offset: usize);
}
