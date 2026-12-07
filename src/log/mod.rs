use crate::{config::LogConfig, view::ansi};
use chrono::{DateTime, Local, NaiveDate};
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

fn sanitize_port(port_name: &str) -> String {
    let name = port_name
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default();
    if name.is_empty() {
        return "serial".into();
    }
    name.chars()
        .map(|c| {
            if c.is_whitespace() || c.is_control() || "\\/:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect()
}

fn open_file(dir: &Path, port: &str, now: DateTime<Local>) -> io::Result<BufWriter<File>> {
    let stamp = now.format("%Y%m%d");
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(format!("{port}-{stamp}.log")))?;
    Ok(BufWriter::new(file))
}

pub struct LogSink {
    writer: BufWriter<File>,
    dir: PathBuf,
    port: String,
    date: NaiveDate,
    bytes: Vec<u8>,
    last_rx: Option<(Instant, DateTime<Local>)>,
    streaming: bool,
    ansi: ansi::Parser,
    last_flush: Instant,
}

impl LogSink {
    pub fn open(cfg: &LogConfig, port_name: &str) -> io::Result<Self> {
        Self::open_at(cfg, port_name, Local::now())
    }

    fn open_at(cfg: &LogConfig, port_name: &str, now: DateTime<Local>) -> io::Result<Self> {
        fs::create_dir_all(&cfg.path)?;
        let port = sanitize_port(port_name);
        Ok(Self {
            writer: open_file(&cfg.path, &port, now)?,
            dir: cfg.path.clone(),
            port,
            date: now.date_naive(),
            bytes: Vec::new(),
            last_rx: None,
            streaming: false,
            ansi: ansi::Parser::default(),
            last_flush: Instant::now(),
        })
    }

    fn prefix(&mut self, now: DateTime<Local>) -> io::Result<()> {
        let date = now.date_naive();
        if date != self.date {
            self.writer.flush()?;
            self.writer = open_file(&self.dir, &self.port, now)?;
            self.date = date;
            self.last_flush = Instant::now();
        }
        let ts = now.format("%Y-%m-%d %H:%M:%S%.3f");
        write!(self.writer, "[{ts}] ")
    }

    fn end(&mut self, now: DateTime<Local>, explicit: bool) -> io::Result<()> {
        if !self.streaming && self.bytes.is_empty() {
            self.last_rx = None;
            return Ok(());
        }
        if explicit || self.last_rx.is_some() {
            if !self.streaming {
                // Keep an unfinished line on the date its bytes arrived.
                let ts = self.last_rx.map_or(now, |(_, received)| {
                    if received.date_naive() == now.date_naive() {
                        now
                    } else {
                        received
                    }
                });
                self.prefix(ts)?;
            }
            self.writer.write_all(&self.bytes)?;
            self.writer.write_all(b"\n")?;
            self.bytes.clear();
            self.last_rx = None;
            self.streaming = false;
        }
        Ok(())
    }

    pub fn feed(&mut self, dir: Dir, data: &[u8], now: DateTime<Local>) -> io::Result<()> {
        // 日志只记录接收内容，不记录 TX。
        if !matches!(dir, Dir::Rx) {
            return Ok(());
        }
        let clock = Instant::now();
        self.tick_at(now, clock)?;
        for &byte in data {
            let Some((_, byte)) = self.ansi.feed(byte) else {
                continue;
            };
            if byte == b'\r' {
                // 丢弃所有 \r（如 \n\r 换行格式下的行首 \r），避免时间戳后出现裸 \r 导致编辑器将正文折到下一行。
                continue;
            }
            if byte == b'\n' {
                self.end(now, true)?;
            } else {
                if self.bytes.len() >= 8192 {
                    if !self.streaming {
                        self.prefix(now)?;
                        self.streaming = true;
                    }
                    self.writer.write_all(&self.bytes)?;
                    self.bytes.clear();
                }
                self.last_rx = Some((clock, now));
                self.bytes.push(byte);
            }
        }
        Ok(())
    }

    pub fn tick(&mut self, now: DateTime<Local>) -> io::Result<()> {
        self.tick_at(now, Instant::now())
    }

    fn tick_at(&mut self, now: DateTime<Local>, clock: Instant) -> io::Result<()> {
        if self.last_rx.is_some_and(|(last, received)| {
            clock.duration_since(last) >= Duration::from_millis(50)
                || received.date_naive() != now.date_naive()
        }) {
            self.end(now, false)?;
        }
        if clock.duration_since(self.last_flush) >= Duration::from_secs(1) {
            self.writer.flush()?;
            self.last_flush = clock;
        }
        Ok(())
    }

    pub fn finish(&mut self, now: DateTime<Local>) -> io::Result<()> {
        self.end(now, false)?;
        self.writer.flush()
    }

    pub fn event(&mut self, message: &str, now: DateTime<Local>) -> io::Result<()> {
        self.finish(now)?;
        self.ansi = ansi::Parser::default();
        self.prefix(now)?;
        self.writer.write_all(b"EVENT: ")?;
        let message = message.replace(['\r', '\n'], " ");
        self.writer.write_all(&ansi::strip(message.as_bytes()))?;
        self.writer.write_all(b"\n")?;
        self.writer.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(day: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, day, 19, 10, 0).unwrap()
    }

    #[test]
    fn names_log_with_sanitized_port_and_local_timestamp() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = LogConfig {
            path: tmp.path().join("missing/sub"),
            ..Default::default()
        };
        for (port, expected) in [
            ("COM3", "COM3"),
            ("/dev/ttyUSB0", "ttyUSB0"),
            (r"\\.\COM12", "COM12"),
            ("/dev/a :*?\"<>|\t\0", "a__________"),
            ("", "serial"),
        ] {
            let _log = LogSink::open_at(&cfg, port, at(4)).unwrap();
            assert!(cfg.path.join(format!("{expected}-20261204.log")).is_file());
        }
    }

    #[test]
    fn lines_idle_transfer_markers_and_append() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = LogConfig {
            path: tmp.path().into(),
            ..Default::default()
        };
        let now = at(4);
        let later_same_day = Local.with_ymd_and_hms(2026, 12, 4, 21, 30, 5).unwrap();
        let path = cfg.path.join("COM3-20261204.log");
        let mut log = LogSink::open_at(&cfg, "COM3", now).unwrap();
        log.feed(Dir::Rx, b"one\r\ntwo", now).unwrap();
        log.tick_at(now, Instant::now() + Duration::from_secs(1))
            .unwrap();
        let initial = "[2026-12-04 19:10:00.000] one\n[2026-12-04 19:10:00.000] two\n";
        assert_eq!(fs::read_to_string(&path).unwrap(), initial);
        log.feed(Dir::TransferTx, b"ping\n", now).unwrap();
        log.event("结束传输", now).unwrap();
        drop(log);
        let mut log = LogSink::open_at(&cfg, "COM3", later_same_day).unwrap();
        log.feed(Dir::Tx, b"hidden\n", later_same_day).unwrap();
        log.feed(Dir::Rx, b"last", later_same_day).unwrap();
        log.finish(later_same_day).unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            format!(
                "{initial}[2026-12-04 19:10:00.000] EVENT: 结束传输\n[2026-12-04 21:30:05.000] last\n"
            )
        );
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }

    #[test]
    fn rolls_over_when_writing_on_a_new_local_date() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = LogConfig {
            path: tmp.path().into(),
            ..Default::default()
        };
        let old = at(4);
        let new = at(5);
        let mut log = LogSink::open_at(&cfg, "COM3", old).unwrap();
        log.feed(Dir::Rx, b"old line\nunfinished", old).unwrap();
        log.tick(new).unwrap();
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
        log.feed(Dir::Rx, b"new line\n", new).unwrap();
        assert_eq!(
            fs::read_to_string(cfg.path.join("COM3-20261204.log")).unwrap(),
            "[2026-12-04 19:10:00.000] old line\n[2026-12-04 19:10:00.000] unfinished\n"
        );
        log.event("重连", new).unwrap();
        assert_eq!(
            fs::read_to_string(cfg.path.join("COM3-20261205.log")).unwrap(),
            "[2026-12-05 19:10:00.000] new line\n[2026-12-05 19:10:00.000] EVENT: 重连\n"
        );
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 2);
    }

    #[test]
    fn strips_split_ansi() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = LogConfig {
            path: tmp.path().into(),
            ..Default::default()
        };
        let now = at(4);
        let mut log = LogSink::open_at(&cfg, "COM3", now).unwrap();
        log.feed(Dir::Rx, b"\x1b[3", now).unwrap();
        log.feed(Dir::Rx, b"1mmessage\x1b[0m\x1b[2K\n", now)
            .unwrap();
        log.finish(now).unwrap();
        assert_eq!(
            fs::read_to_string(cfg.path.join("COM3-20261204.log")).unwrap(),
            "[2026-12-04 19:10:00.000] message\n"
        );
    }

    #[test]
    fn strips_cr_and_skips_empty_lines() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = LogConfig {
            path: tmp.path().into(),
            ..Default::default()
        };
        let now = at(4);
        let mut log = LogSink::open_at(&cfg, "COM3", now).unwrap();
        log.feed(Dir::Rx, b"\n\rfirst\n\r\r\nsecond\r\n\n", now)
            .unwrap();
        log.finish(now).unwrap();
        assert_eq!(
            fs::read_to_string(cfg.path.join("COM3-20261204.log")).unwrap(),
            "[2026-12-04 19:10:00.000] first\n[2026-12-04 19:10:00.000] second\n"
        );
    }
}
