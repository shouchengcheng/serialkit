mod manager;
mod worker;

pub use manager::SessionManager;

use crate::{config::LogConfig, protocol::Progress};
use chrono::{DateTime, Local};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SessionId(u64);

#[derive(Debug)]
pub enum Command {
    Send(Vec<u8>),
    StartTransfer { path: PathBuf },
    CancelTransfer,
    SetLog(Option<LogConfig>),
    Close,
}

#[derive(Debug)]
pub enum SessionEvent {
    Opened {
        id: SessionId,
    },
    Rx {
        id: SessionId,
        data: Vec<u8>,
        ts: DateTime<Local>,
    },
    Tx {
        id: SessionId,
        data: Vec<u8>,
        ts: DateTime<Local>,
        during_transfer: bool,
    },
    Transfer {
        id: SessionId,
        progress: Progress,
    },
    TransferDone {
        id: SessionId,
    },
    TransferFailed {
        id: SessionId,
        msg: String,
    },
    LogChanged {
        id: SessionId,
        enabled: bool,
    },
    Error {
        id: SessionId,
        msg: String,
    },
    Closed {
        id: SessionId,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionState {
    Opening,
    Open,
    Transferring,
    Closing,
}
