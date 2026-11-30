use super::{FileTransfer, Progress, XferError};
use crate::transport::Transport;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const SOH: u8 = 1;
const STX: u8 = 2;
const EOT: u8 = 4;
const ACK: u8 = 6;
const NAK: u8 = 0x15;
const CAN: u8 = 0x18;
const RETRIES: usize = 10;

pub fn crc16_xmodem(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
        }
    }
    crc
}

#[derive(Default)]
pub struct Xmodem1k;

fn check_cancel(t: &mut dyn Transport, cancel: &AtomicBool) -> Result<(), XferError> {
    if cancel.load(Ordering::Relaxed) {
        let _ = t.write_all(&[CAN, CAN]);
        return Err(XferError::Cancelled);
    }
    Ok(())
}

fn response(
    t: &mut dyn Transport,
    cancel: &AtomicBool,
    options: &[u8],
    timeout: Duration,
) -> Result<Option<u8>, XferError> {
    let start = Instant::now();
    let mut previous_can = false;
    while start.elapsed() < timeout {
        check_cancel(t, cancel)?;
        let mut byte = [0];
        if t.read(&mut byte)? == 0 {
            continue;
        }
        if byte[0] == CAN && previous_can {
            return Err(XferError::RemoteCancelled);
        }
        previous_can = byte[0] == CAN;
        if options.contains(&byte[0]) {
            return Ok(Some(byte[0]));
        }
    }
    check_cancel(t, cancel)?;
    Ok(None)
}

impl FileTransfer for Xmodem1k {
    fn send(
        &mut self,
        t: &mut dyn Transport,
        data: &[u8],
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Progress),
        inject: &mut dyn FnMut() -> Option<Vec<u8>>,
    ) -> Result<(), XferError> {
        t.set_timeout(Duration::from_millis(10))?;
        let crc = response(t, cancel, b"C\x15", Duration::from_secs(30))?
            .ok_or(XferError::Timeout)?
            == b'C';
        let mut sent = 0;
        let mut block = 1u8;
        let mut short_only = !crc;
        let wait = Duration::from_secs(3);
        while sent < data.len() {
            let mut size = if short_only || data.len() - sent <= 128 {
                128
            } else {
                1024
            };
            let mut accepted = None;
            let mut naks = 0;
            for _ in 0..=RETRIES {
                check_cancel(t, cancel)?;
                let count = size.min(data.len() - sent);
                let mut frame = Vec::with_capacity(size + 5);
                frame.extend([if size == 128 { SOH } else { STX }, block, !block]);
                frame.extend_from_slice(&data[sent..sent + count]);
                frame.resize(size + 3, 0x1a);
                if crc {
                    frame.extend(crc16_xmodem(&frame[3..]).to_be_bytes());
                } else {
                    frame.push(frame[3..].iter().fold(0u8, |sum, &b| sum.wrapping_add(b)));
                }
                t.write_all(&frame)?;
                match response(t, cancel, &[ACK, NAK], wait)? {
                    Some(ACK) => {
                        accepted = Some(count);
                        break;
                    }
                    Some(NAK) if sent == 0 && size == 1024 => {
                        naks += 1;
                        // Repeated rejection of the first 1K block can indicate a 128-byte-only receiver.
                        if naks == 3 {
                            short_only = true;
                            size = 128;
                        }
                    }
                    _ => {}
                }
            }
            sent += accepted.ok_or(XferError::TooManyRetries)?;
            block = block.wrapping_add(1);
            progress(Progress {
                sent,
                total: data.len(),
            });
            loop {
                check_cancel(t, cancel)?;
                let Some(bytes) = inject() else {
                    break;
                };
                t.write_all(&bytes)?;
            }
        }
        for _ in 0..=RETRIES {
            check_cancel(t, cancel)?;
            t.write_all(&[EOT])?;
            if response(t, cancel, &[ACK, NAK], wait)? == Some(ACK) {
                return Ok(());
            }
        }
        Err(XferError::TooManyRetries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::mock::MockTransport;
    #[test]
    fn crc_vector() {
        assert_eq!(crc16_xmodem(b"123456789"), 0x31c3);
    }
    #[test]
    fn full_transfer() {
        let mut t = MockTransport::scripted(b"C", [vec![ACK], vec![ACK], vec![NAK], vec![ACK]]);
        let mut progress = Vec::new();
        Xmodem1k
            .send(
                &mut t,
                &[42; 1030],
                &AtomicBool::new(false),
                &mut |p| progress.push(p.sent),
                &mut || None,
            )
            .unwrap();
        let writes = t.capture().writes();
        assert_eq!(&writes[0][..3], &[STX, 1, 254]);
        assert_eq!(&writes[1][..3], &[SOH, 2, 253]);
        assert_eq!(writes[1][9], 0x1a);
        assert_eq!(writes[2..], [vec![EOT], vec![EOT]]);
        assert_eq!(progress, [1024, 1030]);
    }
    #[test]
    fn nak_retransmits() {
        let mut t = MockTransport::scripted(b"C", [vec![NAK], vec![ACK], vec![ACK]]);
        Xmodem1k
            .send(
                &mut t,
                &[1; 1024],
                &AtomicBool::new(false),
                &mut |_| {},
                &mut || None,
            )
            .unwrap();
        let writes = t.capture().writes();
        assert_eq!(writes[0], writes[1]);
    }
    #[test]
    fn checksum_mode() {
        let mut t = MockTransport::scripted(&[NAK], [vec![ACK], vec![ACK]]);
        Xmodem1k
            .send(
                &mut t,
                b"hi",
                &AtomicBool::new(false),
                &mut |_| {},
                &mut || None,
            )
            .unwrap();
        let frame = &t.capture().writes()[0];
        assert_eq!(frame.len(), 132);
        assert_eq!(
            frame[131],
            (u16::from(b'h') + u16::from(b'i') + 126 * 26) as u8
        );
    }
    #[test]
    fn remote_cancel() {
        let mut t = MockTransport::scripted(b"C", [vec![CAN, CAN]]);
        assert!(matches!(
            Xmodem1k.send(
                &mut t,
                b"x",
                &AtomicBool::new(false),
                &mut |_| {},
                &mut || None
            ),
            Err(XferError::RemoteCancelled)
        ));
    }
    #[test]
    fn local_cancel() {
        let mut t = MockTransport::default();
        assert!(matches!(
            Xmodem1k.send(
                &mut t,
                b"x",
                &AtomicBool::new(true),
                &mut |_| {},
                &mut || None
            ),
            Err(XferError::Cancelled)
        ));
        assert_eq!(t.capture().writes(), [vec![CAN, CAN]]);
    }
    #[test]
    fn injections_between_blocks() {
        let mut t =
            MockTransport::scripted(b"C", [vec![ACK], vec![], vec![], vec![ACK], vec![ACK]]);
        let mut sends = [b"one".to_vec(), b"two".to_vec()].into_iter();
        Xmodem1k
            .send(
                &mut t,
                &[5; 1030],
                &AtomicBool::new(false),
                &mut |_| {},
                &mut || sends.next(),
            )
            .unwrap();
        let writes = t.capture().writes();
        assert_eq!(writes[0][0], STX);
        assert_eq!(writes[1..3], [b"one", b"two"]);
        assert_eq!(writes[3][0], SOH);
    }
}
