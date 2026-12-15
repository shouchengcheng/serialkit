use super::{worker, Command, SessionEvent, SessionId, SessionState};
use crate::{
    config::PortConfig,
    transport::{serial::SerialTransport, Transport},
};
use std::{
    collections::HashMap,
    io,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    thread,
};

struct Handle {
    port: String,
    sender: mpsc::Sender<Command>,
    flags: Arc<worker::Flags>,
    state: SessionState,
    thread: thread::JoinHandle<()>,
}

pub struct SessionManager {
    sessions: HashMap<SessionId, Handle>,
    next_id: u64,
    tx: mpsc::Sender<SessionEvent>,
    rx: mpsc::Receiver<SessionEvent>,
    pending_rx: Arc<AtomicUsize>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self::new(|| {})
    }
}

impl SessionManager {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            sessions: HashMap::new(),
            next_id: 0,
            tx,
            rx,
            pending_rx: Arc::default(),
            wake: Arc::new(wake),
        }
    }
    pub fn open(&mut self, cfg: PortConfig) -> io::Result<SessionId> {
        self.open_serial(cfg, true)
    }
    pub fn open_serial(&mut self, cfg: PortConfig, auto_reconnect: bool) -> io::Result<SessionId> {
        self.open_with_factory(cfg.port_name.clone(), auto_reconnect, move || {
            Ok(Box::new(SerialTransport::open(&cfg, worker::TIMEOUT)?))
        })
    }
    pub fn open_with_transport(
        &mut self,
        port: String,
        transport: impl Transport + 'static,
    ) -> io::Result<SessionId> {
        let mut transport = Some(transport);
        self.open_with_factory(port, false, move || {
            transport
                .take()
                .map(|t| Box::new(t) as Box<dyn Transport>)
                .ok_or_else(|| io::ErrorKind::NotConnected.into())
        })
    }
    pub fn open_with_factory(
        &mut self,
        port: String,
        auto_reconnect: bool,
        open: impl FnMut() -> io::Result<Box<dyn Transport>> + Send + 'static,
    ) -> io::Result<SessionId> {
        if port.trim().is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "请选择串口"));
        }
        if self.sessions.values().any(|h| {
            if cfg!(windows) {
                h.port.eq_ignore_ascii_case(&port)
            } else {
                h.port == port
            }
        }) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "此串口已被会话占用",
            ));
        }
        self.next_id += 1;
        let id = SessionId(self.next_id);
        let (sender, commands) = mpsc::channel();
        let flags = Arc::new(worker::Flags {
            cancel: AtomicBool::new(false),
            close: AtomicBool::new(false),
        });
        let events = worker::Emitter::new(
            id,
            self.tx.clone(),
            self.pending_rx.clone(),
            self.wake.clone(),
        );
        let worker_flags = flags.clone();
        let port_name = port.clone();
        let thread = thread::Builder::new()
            .name(format!("serialkit-{}", id.0))
            .spawn(move || {
                worker::run(
                    open,
                    port_name,
                    auto_reconnect,
                    commands,
                    worker_flags,
                    events,
                )
            })?;
        self.sessions.insert(
            id,
            Handle {
                port,
                sender,
                flags,
                state: SessionState::Opening,
                thread,
            },
        );
        Ok(id)
    }
    pub fn state(&self, id: SessionId) -> Option<SessionState> {
        self.sessions.get(&id).map(|h| h.state)
    }
    pub fn route(&mut self, id: SessionId, command: Command) -> io::Result<()> {
        let handle = self
            .sessions
            .get_mut(&id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "会话未打开"))?;
        if handle.state == SessionState::Closing {
            return Err(io::Error::new(io::ErrorKind::NotConnected, "会话正在关闭"));
        }
        let next = match command {
            Command::Close => {
                handle.flags.close.store(true, Ordering::Relaxed);
                handle.flags.cancel.store(true, Ordering::Relaxed);
                Some(SessionState::Closing)
            }
            Command::CancelTransfer => {
                if handle.state == SessionState::Transferring {
                    handle.flags.cancel.store(true, Ordering::Relaxed);
                }
                return Ok(());
            }
            Command::StopWorkflow => {
                // Abort an in-flight Xmodem step even though the command is deferred
                // until transfer() returns to the main loop.
                handle.flags.cancel.store(true, Ordering::Relaxed);
                None
            }
            Command::StartTransfer { .. } => {
                if handle.state != SessionState::Open {
                    return Err(io::Error::new(
                        io::ErrorKind::WouldBlock,
                        "当前不能开始传输",
                    ));
                }
                handle.flags.cancel.store(false, Ordering::Relaxed);
                Some(SessionState::Transferring)
            }
            Command::Send(_) | Command::RunScript(_) | Command::RunWorkflow { .. }
                if handle.state == SessionState::Reconnecting =>
            {
                return Err(io::Error::new(io::ErrorKind::WouldBlock, "串口正在重连"));
            }
            Command::RunWorkflow { .. } if handle.state == SessionState::Transferring => {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "传输进行中，不能启动工作流",
                ));
            }
            _ => None,
        };
        let sent = handle.sender.send(command);
        // A worker may see the close flag and exit before the queued Close arrives.
        if sent.is_err() && next != Some(SessionState::Closing) {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "会话线程已退出"));
        }
        if let Some(state) = next {
            handle.state = state;
        }
        Ok(())
    }
    pub fn close(&mut self, id: SessionId) -> io::Result<()> {
        self.route(id, Command::Close)
    }
    pub fn try_event(&mut self) -> Option<SessionEvent> {
        let event = self.rx.try_recv().ok()?;
        self.observe(&event);
        Some(event)
    }
    fn observe(&mut self, event: &SessionEvent) {
        match *event {
            SessionEvent::Rx { .. } => {
                self.pending_rx.fetch_sub(1, Ordering::Relaxed);
            }
            SessionEvent::Opened { id } => {
                if let Some(h) = self
                    .sessions
                    .get_mut(&id)
                    .filter(|h| h.state == SessionState::Opening)
                {
                    h.state = SessionState::Open;
                }
            }
            SessionEvent::Reconnecting { id, .. } | SessionEvent::Reconnected { id } => {
                if let Some(h) = self
                    .sessions
                    .get_mut(&id)
                    .filter(|h| h.state != SessionState::Closing)
                {
                    h.state = if matches!(event, SessionEvent::Reconnected { .. }) {
                        SessionState::Open
                    } else {
                        SessionState::Reconnecting
                    };
                }
            }
            SessionEvent::Transfer { id, .. } | SessionEvent::TransferStep { id, .. } => {
                if let Some(h) = self
                    .sessions
                    .get_mut(&id)
                    .filter(|h| h.state == SessionState::Open)
                {
                    // Workflow-driven transfer() never goes through StartTransfer routing.
                    h.state = SessionState::Transferring;
                }
            }
            SessionEvent::TransferDone { id } | SessionEvent::TransferFailed { id, .. } => {
                if let Some(h) = self
                    .sessions
                    .get_mut(&id)
                    .filter(|h| h.state == SessionState::Transferring)
                {
                    h.state = SessionState::Open;
                }
            }
            SessionEvent::Closed { id } => {
                if let Some(h) = self.sessions.remove(&id) {
                    let _ = h.thread.join();
                }
            }
            _ => {}
        }
    }
}

impl Drop for SessionManager {
    fn drop(&mut self) {
        for h in self.sessions.values() {
            h.flags.close.store(true, Ordering::Relaxed);
            h.flags.cancel.store(true, Ordering::Relaxed);
            let _ = h.sender.send(Command::Close);
        }
        for (_, h) in self.sessions.drain() {
            let _ = h.thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::mock::MockTransport;
    use std::time::{Duration, Instant};

    fn until(mgr: &mut SessionManager, predicate: impl Fn(&SessionEvent) -> bool) -> SessionEvent {
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            let event = mgr
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            mgr.observe(&event);
            if predicate(&event) {
                return event;
            }
        }
    }

    #[test]
    fn read_disconnect_retries_and_keeps_log() {
        let mut mgr = SessionManager::default();
        let t = MockTransport::loopback();
        let disconnect = t.disconnect_flag();
        let mut t = Some(t);
        let mut attempts = 0;
        let id = mgr
            .open_with_factory("retry".into(), true, move || {
                attempts += 1;
                match attempts {
                    1 => Ok(Box::new(t.take().unwrap())),
                    2 => Err(io::ErrorKind::NotFound.into()),
                    _ => Ok(Box::new(MockTransport::loopback())),
                }
            })
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        mgr.route(
            id,
            Command::SetLog(Some(crate::config::LogConfig {
                path: dir.path().into(),
                ..Default::default()
            })),
        )
        .unwrap();
        until(&mut mgr, |e| {
            matches!(e, SessionEvent::LogChanged { enabled: true, .. })
        });
        disconnect.store(true, Ordering::Relaxed);
        until(&mut mgr, |e| matches!(e, SessionEvent::Reconnecting { .. }));
        assert_eq!(mgr.state(id), Some(SessionState::Reconnecting));
        until(&mut mgr, |e| matches!(e, SessionEvent::Reconnected { .. }));
        assert_eq!(mgr.state(id), Some(SessionState::Open));
        mgr.route(id, Command::Send(b"after\n".to_vec())).unwrap();
        until(
            &mut mgr,
            |e| matches!(e, SessionEvent::Rx { data, .. } if data == b"after\n"),
        );
        mgr.close(id).unwrap();
        until(&mut mgr, |e| matches!(e, SessionEvent::Closed { .. }));
        let mut log = String::new();
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name();
            let name = name.to_str().unwrap();
            assert!(name.starts_with("retry-") && name.ends_with(".log"));
            log.push_str(&std::fs::read_to_string(entry.path()).unwrap());
        }
        assert!(
            log.contains("EVENT: 串口断开")
                && log.contains("EVENT: 已重连")
                && log.contains("] after")
        );
    }

    #[test]
    fn transfer_disconnect_fails_transfer_and_close_aborts_retry() {
        let mut mgr = SessionManager::default();
        let t = MockTransport::default();
        let disconnect = t.disconnect_flag();
        let mut t = Some(t);
        let id = mgr
            .open_with_factory("xmodem".into(), true, move || {
                t.take()
                    .map(|t| Box::new(t) as Box<dyn Transport>)
                    .ok_or_else(|| io::ErrorKind::NotFound.into())
            })
            .unwrap();
        until(&mut mgr, |e| matches!(e, SessionEvent::Opened { .. }));
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"firmware").unwrap();
        mgr.route(
            id,
            Command::StartTransfer {
                path: file.path().into(),
                block_size: crate::protocol::xmodem::BlockSize::B1024,
            },
        )
        .unwrap();
        until(&mut mgr, |e| matches!(e, SessionEvent::Transfer { .. }));
        disconnect.store(true, Ordering::Relaxed);
        until(
            &mut mgr,
            |e| matches!(e, SessionEvent::TransferFailed { msg, .. } if msg.contains("串口断开")),
        );
        until(&mut mgr, |e| matches!(e, SessionEvent::Reconnecting { .. }));
        let started = Instant::now();
        mgr.close(id).unwrap();
        until(&mut mgr, |e| matches!(e, SessionEvent::Closed { .. }));
        assert!(started.elapsed() < Duration::from_millis(900));
    }

    #[test]
    fn write_disconnect_closes_when_reconnect_disabled() {
        let mut mgr = SessionManager::default();
        let mut t = Some(MockTransport::loopback().with_write_disconnect());
        let id = mgr
            .open_with_factory("no-retry".into(), false, move || {
                Ok(Box::new(t.take().expect("reconnect disabled")))
            })
            .unwrap();
        until(&mut mgr, |e| matches!(e, SessionEvent::Opened { .. }));
        mgr.route(id, Command::Send(b"probe".to_vec())).unwrap();
        let error = mgr.rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(error, SessionEvent::Error { msg, .. } if msg.contains("串口断开")));
        let closed = mgr.rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(closed, SessionEvent::Closed { .. }));
    }

    #[test]
    fn scheduled_send_delays_and_cancels() {
        use super::super::script::parse;
        let mut mgr = SessionManager::default();
        let t = MockTransport::default();
        let capture = t.capture();
        let id = mgr.open_with_transport("schedule".into(), t).unwrap();
        let tx = |e: &SessionEvent| matches!(e, SessionEvent::Tx { .. });
        let delay = Duration::from_millis(60);
        let started = Instant::now();
        mgr.route(id, Command::SetPeriodic(Some((b"tick".to_vec(), delay))))
            .unwrap();
        until(&mut mgr, tx);
        assert!(started.elapsed() >= delay);
        mgr.route(id, Command::SetPeriodic(None)).unwrap();
        mgr.route(
            id,
            Command::RunScript(parse("first\ndelay 60\nsecond\ndelay 500\nnever").unwrap()),
        )
        .unwrap();
        let is_tx = |want: &'static [u8]| move |e: &SessionEvent| matches!(e, SessionEvent::Tx { data, .. } if data == want);
        let first = until(&mut mgr, is_tx(b"first"));
        let second = until(&mut mgr, is_tx(b"second"));
        let (SessionEvent::Tx { ts: first, .. }, SessionEvent::Tx { ts: second, .. }) =
            (first, second)
        else {
            unreachable!()
        };
        assert!((second - first).num_milliseconds() >= 59);
        mgr.route(id, Command::StopScript).unwrap();
        until(&mut mgr, |e| {
            matches!(e, SessionEvent::ScriptRunning { running: false, .. })
        });
        assert!(mgr.rx.recv_timeout(Duration::from_millis(550)).is_err());
        assert_eq!(
            &capture.writes()[capture.writes().len() - 2..],
            [b"first".to_vec(), b"second".to_vec()]
        );
    }

    #[test]
    fn workflow_expect_resends_then_matches() {
        use super::super::workflow::parse;
        let mut mgr = SessionManager::default();
        // First write (initial send) gets noise; second write (interval resend) gets PONG.
        let t = MockTransport::scripted(&[], [b"noise".to_vec(), b"noise PONG ok".to_vec()]);
        let capture = t.capture();
        let id = mgr.open_with_transport("wf".into(), t).unwrap();
        until(&mut mgr, |e| matches!(e, SessionEvent::Opened { .. }));
        mgr.route(
            id,
            Command::RunWorkflow {
                steps: parse(
                    r#"send "PING\r\n"
expect /PONG/ interval=40 timeout=2000"#,
                )
                .unwrap(),
                firmware: None,
            },
        )
        .unwrap();
        until(&mut mgr, |e| matches!(e, SessionEvent::WorkflowDone { .. }));
        assert!(
            capture
                .writes()
                .iter()
                .filter(|w| w.as_slice() == b"PING\r\n")
                .count()
                >= 2
        );
    }

    #[test]
    fn workflow_expect_timeout_fails() {
        use super::super::workflow::parse;
        let mut mgr = SessionManager::default();
        let id = mgr
            .open_with_transport("wf-timeout".into(), MockTransport::default())
            .unwrap();
        until(&mut mgr, |e| matches!(e, SessionEvent::Opened { .. }));
        mgr.route(
            id,
            Command::RunWorkflow {
                steps: parse(
                    r#"send "X"
expect /NEVER/ timeout=80"#,
                )
                .unwrap(),
                firmware: None,
            },
        )
        .unwrap();
        until(
            &mut mgr,
            |e| matches!(e, SessionEvent::WorkflowFailed { msg, .. } if msg.contains("超时")),
        );
    }
    #[test]
    fn loopback_session_routes_and_closes() {
        let mut mgr = SessionManager::default();
        let transport = MockTransport::loopback();
        let capture = transport.capture();
        let id = mgr.open_with_transport("loop".into(), transport).unwrap();
        assert!(mgr
            .open_with_transport("loop".into(), MockTransport::loopback())
            .is_err());
        mgr.route(id, Command::Send(b"hello".to_vec())).unwrap();
        for expected in ["opened", "tx", "rx", "closed"] {
            let ev = mgr.rx.recv_timeout(Duration::from_secs(2)).unwrap();
            mgr.observe(&ev);
            match (expected, ev) {
                ("opened", SessionEvent::Opened { id: actual })
                | ("closed", SessionEvent::Closed { id: actual }) => assert_eq!(id, actual),
                (
                    "tx",
                    SessionEvent::Tx {
                        id: actual, data, ..
                    },
                )
                | (
                    "rx",
                    SessionEvent::Rx {
                        id: actual, data, ..
                    },
                ) => {
                    assert_eq!(id, actual);
                    assert_eq!(data, b"hello");
                }
                (_, ev) => panic!("unexpected event: {ev:?}"),
            }
            if expected == "rx" {
                mgr.close(id).unwrap();
            }
        }
        assert_eq!(capture.writes(), [b"hello".to_vec()]);
        assert_eq!(mgr.state(id), None);
    }
}
