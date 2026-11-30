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
        self.spawn(cfg.port_name.clone(), move || {
            Ok(Box::new(SerialTransport::open(&cfg, worker::TIMEOUT)?))
        })
    }
    pub fn open_with_transport(
        &mut self,
        port: String,
        transport: impl Transport + 'static,
    ) -> io::Result<SessionId> {
        self.spawn(port, move || Ok(Box::new(transport)))
    }
    fn spawn(
        &mut self,
        port: String,
        open: impl FnOnce() -> io::Result<Box<dyn Transport>> + Send + 'static,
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
        let thread = thread::Builder::new()
            .name(format!("serialkit-{}", id.0))
            .spawn(move || worker::run(open, commands, worker_flags, events))?;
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
    use std::time::Duration;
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
