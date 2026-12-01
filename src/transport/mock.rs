use super::Transport;
use std::{
    collections::VecDeque,
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

#[derive(Clone, Default)]
pub struct Capture(Arc<Mutex<Vec<Vec<u8>>>>);
impl Capture {
    pub fn writes(&self) -> Vec<Vec<u8>> {
        self.0.lock().unwrap().clone()
    }
}

/// Scripted input can be available immediately or released after each write.
#[derive(Default)]
pub struct MockTransport {
    rx: VecDeque<u8>,
    responses: VecDeque<Vec<u8>>,
    capture: Capture,
    timeout: Duration,
    echo: bool,
    disconnected: Arc<AtomicBool>,
    fail_write: bool,
}
impl MockTransport {
    pub fn scripted(initial: &[u8], responses: impl IntoIterator<Item = Vec<u8>>) -> Self {
        Self {
            rx: initial.iter().copied().collect(),
            responses: responses.into_iter().collect(),
            ..Self::default()
        }
    }
    pub fn loopback() -> Self {
        Self {
            echo: true,
            ..Self::default()
        }
    }
    pub fn capture(&self) -> Capture {
        self.capture.clone()
    }
    pub fn disconnect_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.disconnected)
    }
    pub fn with_write_disconnect(mut self) -> Self {
        self.fail_write = true;
        self
    }
}
impl Transport for MockTransport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.disconnected.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let n = buf.len().min(self.rx.len());
        for (slot, byte) in buf[..n].iter_mut().zip(self.rx.drain(..n)) {
            *slot = byte;
        }
        if n == 0 && !buf.is_empty() {
            thread::sleep(self.timeout);
        }
        Ok(n)
    }
    fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        if self.fail_write || self.disconnected.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.capture.0.lock().unwrap().push(data.to_vec());
        if self.echo {
            self.rx.extend(data);
        }
        if let Some(response) = self.responses.pop_front() {
            self.rx.extend(response);
        }
        Ok(())
    }
    fn set_timeout(&mut self, t: Duration) -> io::Result<()> {
        self.timeout = t;
        Ok(())
    }
}
