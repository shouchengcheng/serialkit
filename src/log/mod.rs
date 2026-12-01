use crate::{config::LogConfig, view::ansi};
use chrono::{DateTime, Local};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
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
    ansi: ansi::Parser,
}

struct Writer {
    file: Option<BufWriter<File>>,
    size: u64,
    max_size: Option<u64>,
    path: PathBuf,
}

impl Writer {
    fn rotate_if_needed(&mut self) -> io::Result<()> {
        if self.max_size.is_none_or(|max| self.size <= max) {
            return Ok(());
        }
        self.flush()?;
        // Windows requires the current file to be closed before renaming it.
        drop(self.file.take());
        for n in (1..=5).rev() {
            let from = if n == 1 {
                self.path.clone()
            } else {
                archive(&self.path, n - 1)
            };
            match fs::rename(from, archive(&self.path, n)) {
                Ok(()) => {}
                Err(e) if n > 1 && e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        self.file = Some(BufWriter::new(append(&self.path)?));
        self.size = 0;
        Ok(())
    }
}

impl Write for Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self
            .file
            .as_mut()
            .ok_or(io::ErrorKind::BrokenPipe)?
            .write(buf)?;
        self.size += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.as_mut().ok_or(io::ErrorKind::BrokenPipe)?.flush()
    }
}

fn append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

fn archive(path: &Path, n: u8) -> PathBuf {
    let mut name = path.file_stem().unwrap_or_default().to_os_string();
    name.push(format!(".{n}"));
    if let Some(ext) = path.extension() {
        name.push(".");
        name.push(ext);
    }
    path.with_file_name(name)
}

pub struct LogSink {
    writer: Writer,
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
        let file = append(&cfg.path)?;
        let mut writer = Writer {
            size: file.metadata()?.len(),
            file: Some(BufWriter::new(file)),
            max_size: cfg.max_size_mb.map(|mb| u64::from(mb.max(1)) * 1024 * 1024),
            path: cfg.path.clone(),
        };
        writer.rotate_if_needed()?;
        Ok(Self {
            writer,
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
            self.writer.rotate_if_needed()?;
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
            let Some((_, byte)) = self.lines[i].ansi.feed(byte) else {
                continue;
            };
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
                    if self
                        .writer
                        .max_size
                        .is_some_and(|max| self.writer.size > max)
                    {
                        self.end(dir, now, false)?;
                    }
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
        for line in &mut self.lines {
            line.ansi = ansi::Parser::default();
        }
        self.prefix("EVENT", now)?;
        let message = message.replace(['\r', '\n'], " ");
        self.writer.write_all(&ansi::strip(message.as_bytes()))?;
        self.writer.write_all(b"\n")?;
        self.writer.rotate_if_needed()?;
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
            max_size_mb: None,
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

    #[test]
    fn strips_split_ansi_and_keeps_five_archives() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("serial.log");
        let mut log = LogSink::open(&LogConfig {
            path: path.clone(),
            ..Default::default()
        })
        .unwrap();
        log.writer.max_size = Some(45);
        let now = Local::now();
        for n in 0..7 {
            log.feed(Dir::Rx, b"\x1b[3", now).unwrap();
            log.feed(
                Dir::Rx,
                format!("1mmessage number {n}\x1b[0m\x1b[2K\n").as_bytes(),
                now,
            )
            .unwrap();
        }
        log.feed(Dir::Rx, b"new log\n", now).unwrap();
        log.finish(now).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("RX: new log"));
        for n in 1..=5 {
            let text = fs::read_to_string(archive(&path, n)).unwrap();
            assert!(text.contains(&format!("RX: message number {}\n", 7 - n)));
            assert!(!text.contains('\x1b'));
        }
        assert!(!archive(&path, 6).exists());
    }
}
