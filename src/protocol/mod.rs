//! 文件传输协议抽象：Xmodem-1K，以后可加 Ymodem/Zmodem。
use std::fmt;
use std::io;
use std::sync::atomic::AtomicBool;

use crate::transport::Transport;

pub mod xmodem;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub sent: usize,
    pub total: usize,
}

#[derive(Debug)]
pub enum XferError {
    Io(io::Error),
    /// 本地用户取消
    Cancelled,
    /// 接收方发来 CAN
    RemoteCancelled,
    /// 等待接收方握手超时
    Timeout,
    TooManyRetries,
}

impl fmt::Display for XferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            XferError::Io(e) => write!(f, "I/O 错误: {e}"),
            XferError::Cancelled => write!(f, "已取消"),
            XferError::RemoteCancelled => write!(f, "接收方取消"),
            XferError::Timeout => write!(f, "等待接收方超时"),
            XferError::TooManyRetries => write!(f, "重试次数过多"),
        }
    }
}

impl std::error::Error for XferError {}

impl From<io::Error> for XferError {
    fn from(e: io::Error) -> Self {
        XferError::Io(e)
    }
}

pub trait FileTransfer {
    fn send(
        &mut self,
        t: &mut dyn Transport,
        data: &[u8],
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Progress),
        // 每次收到 ACK 后、发下一块前调用，取出待插入的用户命令（R6）
        inject: &mut dyn FnMut() -> Option<Vec<u8>>,
        // 汇报传输各阶段详细步骤，便于定位卡住位置
        step: &mut dyn FnMut(String),
    ) -> Result<(), XferError>;
}
