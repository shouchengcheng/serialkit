use super::Transport;
use crate::config::{DataBits, FlowControl, Parity, PortConfig, StopBits};
use std::{
    io, thread,
    time::{Duration, Instant},
};

const WRITE_STALL_TIMEOUT: Duration = Duration::from_secs(5);

pub struct SerialTransport {
    port: Box<dyn serialport::SerialPort>,
    read_timeout: Duration,
}

impl SerialTransport {
    pub fn open(cfg: &PortConfig, timeout: Duration) -> io::Result<Self> {
        let port = serialport::new(&cfg.port_name, cfg.baud)
            .data_bits(match cfg.data_bits {
                DataBits::Five => serialport::DataBits::Five,
                DataBits::Six => serialport::DataBits::Six,
                DataBits::Seven => serialport::DataBits::Seven,
                DataBits::Eight => serialport::DataBits::Eight,
            })
            .stop_bits(match cfg.stop_bits {
                StopBits::One => serialport::StopBits::One,
                StopBits::Two => serialport::StopBits::Two,
            })
            .parity(match cfg.parity {
                Parity::None => serialport::Parity::None,
                Parity::Odd => serialport::Parity::Odd,
                Parity::Even => serialport::Parity::Even,
            })
            .flow_control(match cfg.flow_control {
                FlowControl::None => serialport::FlowControl::None,
                FlowControl::Software => serialport::FlowControl::Software,
                FlowControl::Hardware => serialport::FlowControl::Hardware,
            })
            .timeout(timeout)
            .open()?;
        Ok(Self {
            port,
            read_timeout: timeout,
        })
    }
}

/// 串口为了保持读循环响应，打开时设置了较短的读超时（10 ms）。
/// 在 Windows 上 `serialport::set_timeout` 会同时设置 `WriteTotalTimeoutConstant`，
/// 若写大包（如 Xmodem-1K 的 1029 字节，115200 bps 需 ~89 ms）时仍用 10 ms 超时，
/// Windows 会在 10 ms 时取消正在传输的 USB WriteFile IRP，导致部分驱动丢字节或粘包。
/// 因此写入前临时放宽超时至 `WRITE_STALL_TIMEOUT`，写完后恢复原读超时，并兼容部分写入重试。
fn write_all_with_retry<W: io::Write + ?Sized>(
    writer: &mut W,
    mut data: &[u8],
    stall_timeout: Duration,
) -> io::Result<()> {
    let mut last_progress = Instant::now();
    while !data.is_empty() {
        match writer.write(data) {
            Ok(0) => {
                if last_progress.elapsed() >= stall_timeout {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "串口写入超时（缓冲区持续未就绪）",
                    ));
                }
                thread::sleep(Duration::from_millis(1));
            }
            Ok(n) => {
                data = &data[n..];
                last_progress = Instant::now();
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::Interrupted
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                ) =>
            {
                if last_progress.elapsed() >= stall_timeout {
                    return Err(e);
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

impl Transport for SerialTransport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.port.read(buf) {
            Ok(0) if !buf.is_empty() => Err(io::ErrorKind::UnexpectedEof.into()),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::Interrupted
                ) =>
            {
                Ok(0)
            }
            result => result,
        }
    }
    fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        let raised = self.read_timeout < WRITE_STALL_TIMEOUT;
        if raised {
            self.port.set_timeout(WRITE_STALL_TIMEOUT)?;
        }
        let result = write_all_with_retry(&mut *self.port, data, WRITE_STALL_TIMEOUT);
        if raised {
            let _ = self.port.set_timeout(self.read_timeout);
        }
        result
    }
    fn set_timeout(&mut self, t: Duration) -> io::Result<()> {
        self.port.set_timeout(t)?;
        self.read_timeout = t;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    struct ScriptedWriter {
        steps: VecDeque<io::Result<usize>>,
        written: Vec<u8>,
    }
    impl io::Write for ScriptedWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            match self.steps.pop_front().unwrap_or(Ok(0)) {
                Ok(n) => {
                    let take = n.min(buf.len());
                    self.written.extend_from_slice(&buf[..take]);
                    Ok(take)
                }
                Err(e) => Err(e),
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn write_retries_partial_zero_and_timeouts() {
        let mut w = ScriptedWriter {
            steps: VecDeque::from([
                Ok(4),
                Ok(0),
                Err(io::ErrorKind::TimedOut.into()),
                Err(io::ErrorKind::WouldBlock.into()),
                Ok(3),
                Err(io::ErrorKind::Interrupted.into()),
                Ok(5),
            ]),
            written: Vec::new(),
        };
        write_all_with_retry(&mut w, b"hello world!", Duration::from_secs(1)).unwrap();
        assert_eq!(w.written, b"hello world!");
    }

    #[test]
    fn write_fails_after_stall_timeout() {
        let mut w = ScriptedWriter {
            steps: VecDeque::new(),
            written: Vec::new(),
        };
        let err = write_all_with_retry(&mut w, b"abc", Duration::from_millis(15)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn write_propagates_hard_error_immediately() {
        let mut w = ScriptedWriter {
            steps: VecDeque::from([Err(io::ErrorKind::BrokenPipe.into())]),
            written: Vec::new(),
        };
        let err = write_all_with_retry(&mut w, b"abc", Duration::from_secs(5)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::BrokenPipe);
    }
}
