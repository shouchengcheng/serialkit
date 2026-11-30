use crate::config::LogConfig;
use chrono::{DateTime, Local};
use std::{
    fs::{File, OpenOptions},
    io::{self, BufWriter, Write},
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub enum Dir {
    Rx,
    Tx,
    TransferTx,
}
impl Dir {
    fn label(self) -> &'static str {
        match self {
            Self::Rx => "RX",
            Self::Tx => "TX",
            Self::TransferTx => "TX(传输中)",
        }
    }
    fn index(self) -> usize {
        self as usize
    }
}

#[derive(Default)]
struct Line {
    bytes: Vec<u8>,
    last: Option<Instant>,
    streaming: bool,
}

pub struct LogSink {
    writer: BufWriter<File>,
    log_tx: bool,
    lines: [Line; 3],
    streaming: Option<Dir>,
    last_flush: Instant,
}
impl LogSink {
    pub fn open(cfg: &LogConfig) -> io::Result<Self> {
        if let Some(parent) = cfg.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&cfg.path)?;
        Ok(Self {
            writer: BufWriter::new(file),
            log_tx: cfg.log_tx,
            lines: Default::default(),
            streaming: None,
            last_flush: Instant::now(),
        })
    }
    fn prefix(&mut self, dir: &str, now: DateTime<Local>) -> io::Result<()> {
        write!(
            self.writer,
            "[{}] {dir}: ",
            now.format("%Y-%m-%d %H:%M:%S%.3f")
        )
    }
    fn end(&mut self, dir: Dir, now: DateTime<Local>, explicit: bool) -> io::Result<()> {
        let i = dir.index();
        if explicit || self.lines[i].last.is_some() {
            if !self.lines[i].streaming {
                self.prefix(dir.label(), now)?;
            }
            let bytes = &self.lines[i].bytes;
            self.writer
                .write_all(bytes.strip_suffix(b"\r").unwrap_or(bytes))?;
            self.writer.write_all(b"\n")?;
            self.lines[i].bytes.clear();
            self.lines[i].last = None;
            if self.lines[i].streaming {
                self.streaming = None;
                self.lines[i].streaming = false;
            }
        }
        Ok(())
    }
    pub fn feed(&mut self, dir: Dir, data: &[u8], now: DateTime<Local>) -> io::Result<()> {
        if !matches!(dir, Dir::Rx) && !self.log_tx {
            return Ok(());
        }
        let clock = Instant::now();
        self.tick_at(now, clock)?;
        if let Some(active) = self.streaming.filter(|d| d.index() != dir.index()) {
            self.end(active, now, false)?;
        }
        let i = dir.index();
        for &byte in data {
            if byte == b'\n' {
                self.end(dir, now, true)?;
            } else {
                if self.lines[i].bytes.len() >= 8192 {
                    if !self.lines[i].streaming {
                        self.prefix(dir.label(), now)?;
                        self.streaming = Some(dir);
                        self.lines[i].streaming = true;
                    }
                    self.writer.write_all(&self.lines[i].bytes)?;
                    self.lines[i].bytes.clear();
                }
                self.lines[i].last = Some(clock);
                self.lines[i].bytes.push(byte);
            }
        }
        Ok(())
    }
    pub fn tick(&mut self, now: DateTime<Local>) -> io::Result<()> {
        self.tick_at(now, Instant::now())
    }
    fn tick_at(&mut self, now: DateTime<Local>, clock: Instant) -> io::Result<()> {
        for dir in [Dir::Rx, Dir::Tx, Dir::TransferTx] {
            if self.lines[dir.index()]
                .last
                .is_some_and(|last| clock.duration_since(last) >= Duration::from_millis(50))
            {
                if let Some(active) = self.streaming.filter(|d| d.index() != dir.index()) {
                    self.end(active, now, false)?;
                }
                self.end(dir, now, false)?;
            }
        }
        if clock.duration_since(self.last_flush) >= Duration::from_secs(1) {
            self.writer.flush()?;
            self.last_flush = clock;
        }
        Ok(())
    }
    pub fn finish(&mut self, now: DateTime<Local>) -> io::Result<()> {
        if let Some(active) = self.streaming {
            self.end(active, now, false)?;
        }
        for dir in [Dir::Rx, Dir::Tx, Dir::TransferTx] {
            self.end(dir, now, false)?;
        }
        self.writer.flush()
    }
    pub fn event(&mut self, message: &str, now: DateTime<Local>) -> io::Result<()> {
        self.finish(now)?;
        self.prefix("EVENT", now)?;
        writeln!(self.writer, "{}", message.replace(['\r', '\n'], " "))?;
        self.writer.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lines_idle_transfer_markers_and_append() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = LogConfig {
            path: tmp.path().join("missing").join("sub").join("serial.log"),
            log_tx: true,
        };
        let mut log = LogSink::open(&cfg).unwrap();
        let now = Local::now();
        log.feed(Dir::Rx, b"one\r\ntwo", now).unwrap();
        log.tick_at(now, Instant::now() + Duration::from_secs(1))
            .unwrap();
        log.feed(Dir::TransferTx, b"ping\n", now).unwrap();
        log.event("结束传输", now).unwrap();
        drop(log);
        let mut log = LogSink::open(&LogConfig {
            log_tx: false,
            ..cfg.clone()
        })
        .unwrap();
        log.feed(Dir::Tx, b"hidden\n", now).unwrap();
        log.feed(Dir::Rx, b"last", now).unwrap();
        log.finish(now).unwrap();
        let text = std::fs::read_to_string(cfg.path).unwrap();
        let lines: Vec<_> = text
            .lines()
            .map(|l| l.split_once("] ").unwrap().1)
            .collect();
        assert_eq!(
            lines,
            [
                "RX: one",
                "RX: two",
                "TX(传输中): ping",
                "EVENT: 结束传输",
                "RX: last"
            ]
        );
    }
}
