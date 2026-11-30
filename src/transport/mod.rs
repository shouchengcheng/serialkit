//! 传输层抽象：串口、Mock，以后可加 TCP/Telnet。
use std::io;
use std::time::Duration;

pub mod mock;
pub mod serial;

pub trait Transport: Send {
    /// 读取数据；超时无数据时返回 `Ok(0)`。
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize>;
    fn write_all(&mut self, data: &[u8]) -> io::Result<()>;
    fn set_timeout(&mut self, t: Duration) -> io::Result<()>;
}
