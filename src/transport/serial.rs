use super::Transport;
use crate::config::{DataBits, FlowControl, Parity, PortConfig, StopBits};
use std::{io, time::Duration};

pub struct SerialTransport(Box<dyn serialport::SerialPort>);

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
        Ok(Self(port))
    }
}

impl Transport for SerialTransport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.0.read(buf) {
            Ok(0) if !buf.is_empty() => Err(io::ErrorKind::UnexpectedEof.into()),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                Ok(0)
            }
            result => result,
        }
    }
    fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        self.0.write_all(data)
    }
    fn set_timeout(&mut self, t: Duration) -> io::Result<()> {
        Ok(self.0.set_timeout(t)?)
    }
}
