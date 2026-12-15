mod manager;
pub mod script;
mod worker;
pub mod workflow;

pub use manager::SessionManager;

use crate::{
    config::LogConfig,
    protocol::{xmodem::BlockSize, Progress},
};
use chrono::{DateTime, Local};
use script::ScriptStep;
use std::{path::PathBuf, time::Duration};
use workflow::WorkflowStep;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SessionId(u64);

#[derive(Debug)]
pub enum Command {
    Send(Vec<u8>),
    StartTransfer {
        path: PathBuf,
        block_size: BlockSize,
    },
    CancelTransfer,
    SetLog(Option<LogConfig>),
    SetPeriodic(Option<(Vec<u8>, Duration)>),
    RunScript(Vec<ScriptStep>),
    StopScript,
    RunWorkflow {
        steps: Vec<WorkflowStep>,
        firmware: Option<PathBuf>,
    },
    StopWorkflow,
    Close,
}

#[derive(Debug)]
pub enum SessionEvent {
    Opened {
        id: SessionId,
    },
    Reconnecting {
        id: SessionId,
        msg: String,
    },
    Reconnected {
        id: SessionId,
    },
    ScriptRunning {
        id: SessionId,
        running: bool,
    },
    WorkflowRunning {
        id: SessionId,
        running: bool,
    },
    WorkflowStep {
        id: SessionId,
        msg: String,
    },
    WorkflowDone {
        id: SessionId,
    },
    WorkflowFailed {
        id: SessionId,
        msg: String,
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
    TransferStep {
        id: SessionId,
        msg: String,
        ts: DateTime<Local>,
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
    Reconnecting,
    Transferring,
    Closing,
}
