use crate::error::ParserError;
#[cfg(feature = "deadlock")]
use crate::proto::CMsgMatchMetaDataContents;
use crate::proto::EDemoCommands;

#[doc(hidden)]
#[derive(Default)]
pub struct OuterMessage {
    pub msg_type: EDemoCommands,
    pub tick: u32,
    pub buf: Vec<u8>,
    pub compressed: bool,
}

#[doc(hidden)]
pub trait MessageReader: Sized {
    fn command_position(&self) -> usize;
    fn seek_command(&mut self, offset: usize) -> Result<(), ParserError>;
    fn next_header(&mut self) -> Result<Option<super::framing::CommandHeader>, ParserError>;
    fn read_frame_into(&mut self, size: u32, output: &mut Vec<u8>) -> Result<(), ParserError>;

    fn read_next_into(&mut self, message: &mut OuterMessage) -> Result<bool, ParserError> {
        self.read_next_through(message, u32::MAX)
    }

    fn read_next_through(
        &mut self,
        message: &mut OuterMessage,
        target_tick: u32,
    ) -> Result<bool, ParserError> {
        super::message::read_next_into(self, message, target_tick)
    }

    fn read_next_message(&mut self) -> Result<Option<OuterMessage>, ParserError> {
        let mut message = OuterMessage::default();
        Ok(self.read_next_into(&mut message)?.then_some(message))
    }

    fn read_compressed_into(&mut self, size: u32, output: &mut Vec<u8>) -> Result<(), ParserError>;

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
