use crate::proto::EDemoCommands;
use std::io;

#[doc(hidden)]
pub trait BitsWriter {
    fn write_bits(&mut self, amount: u32, value: u64) -> io::Result<()>;
    fn write_bits_unchecked(&mut self, amount: u32, value: u64) -> io::Result<()>;
    fn write_bytes(&mut self, bytes: &[u8]) -> io::Result<()>;
    fn write_bit(&mut self, value: bool) -> io::Result<()>;
    fn write_f32(&mut self, value: f32) -> io::Result<()>;
    fn write_var_u32(&mut self, value: u32) -> io::Result<()>;
    fn write_var_u64(&mut self, value: u64) -> io::Result<()>;
    fn write_var_i32(&mut self, value: i32) -> io::Result<()>;
    fn write_ubit_var(&mut self, value: u32) -> io::Result<()>;
    fn write_ubit_var_fp(&mut self, value: i32) -> io::Result<()>;
    fn write_ubit_var_fp_unchecked(&mut self, value: i32) -> io::Result<()>;
    fn write_normal(&mut self, value: f32) -> io::Result<()>;
    fn write_normal_vec3(&mut self, value: [f32; 3]) -> io::Result<()>;
    fn write_u64_le(&mut self, value: u64) -> io::Result<()>;
    fn write_cstring(&mut self, value: &str) -> io::Result<()>;
    fn write_coordinate(&mut self, value: f32) -> io::Result<()>;
    fn write_angle(&mut self, value: f32, n: u32) -> io::Result<()>;
    fn write_bits_as_bytes(&mut self, bytes: &[u8], n: u32) -> io::Result<()>;
    fn flush(&mut self) -> io::Result<()>;
}
#[doc(hidden)]
pub trait MessageWriter {
    fn write_message(
        &mut self,
        msg_type: EDemoCommands,
        tick: u32,
        payload: &[u8],
    ) -> io::Result<usize>;

    fn write_message_with_compression(
        &mut self,
        msg_type: EDemoCommands,
        tick: u32,
        payload: &[u8],
        compressed: bool,
    ) -> io::Result<usize>;
}
