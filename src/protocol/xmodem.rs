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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BlockSize {
    B128,
    #[default]
    B1024,
}

impl BlockSize {
    pub fn bytes(self) -> usize {
        match self {
            Self::B128 => 128,
            Self::B1024 => 1024,
        }
    }

    fn header(self) -> u8 {
        match self {
            Self::B128 => SOH,
            Self::B1024 => STX,
        }
    }
}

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

#[derive(Clone, Copy, Debug, Default)]
pub struct Xmodem1k {
    pub block_size: BlockSize,
}

impl Xmodem1k {
    pub fn new(block_size: BlockSize) -> Self {
        Self { block_size }
    }
}

fn check_cancel(t: &mut dyn Transport, cancel: &AtomicBool) -> Result<(), XferError> {
    if cancel.load(Ordering::Relaxed) {
        let _ = t.write_all(&[CAN, CAN]);
        return Err(XferError::Cancelled);
    }
    Ok(())
}

fn drain_injections(
    t: &mut dyn Transport,
    cancel: &AtomicBool,
    inject: &mut dyn FnMut() -> Option<Vec<u8>>,
) -> Result<(), XferError> {
    loop {
        check_cancel(t, cancel)?;
        let Some(bytes) = inject() else {
            return Ok(());
        };
        t.write_all(&bytes)?;
    }
}

fn format_bytes_preview(bytes: &[u8]) -> String {
    let shown = &bytes[..bytes.len().min(24)];
    let hex = shown
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ");
    let ascii: String = shown
        .iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                char::from(b)
            } else {
                '.'
            }
        })
        .collect();
    if bytes.len() > shown.len() {
        format!("{hex} … ({} 字节, \"{ascii}\")", bytes.len())
    } else {
        format!("{hex} (\"{ascii}\")")
    }
}

/// 持续等待设备发送 `'C'`（Xmodem-CRC 握手信号），期间允许用户取消。
fn wait_for_handshake_c(
    t: &mut dyn Transport,
    cancel: &AtomicBool,
    step: &mut dyn FnMut(String),
) -> Result<(), XferError> {
    let mut previous_can = false;
    let mut ignored = Vec::new();
    let mut last_report = Instant::now();
    loop {
        check_cancel(t, cancel)?;
        let mut byte = [0];
        if t.read(&mut byte)? == 0 {
            if !ignored.is_empty() && last_report.elapsed() >= Duration::from_secs(1) {
                step(format!(
                    "等待 'C' 期间收到其他字节：{}",
                    format_bytes_preview(&ignored)
                ));
                ignored.clear();
                last_report = Instant::now();
            }
            continue;
        }
        if byte[0] == CAN && previous_can {
            step("握手阶段收到对端 CAN CAN (0x18 0x18)，传输取消".into());
            return Err(XferError::RemoteCancelled);
        }
        previous_can = byte[0] == CAN;
        if byte[0] == b'C' {
            if !ignored.is_empty() {
                step(format!(
                    "握手前忽略其他字节：{}",
                    format_bytes_preview(&ignored)
                ));
            }
            step("收到设备握手 'C' (0x43)，开始按包发送".into());
            return Ok(());
        }
        if ignored.len() < 64 {
            ignored.push(byte[0]);
        }
    }
}

fn response(
    t: &mut dyn Transport,
    cancel: &AtomicBool,
    options: &[u8],
    timeout: Duration,
) -> Result<(Option<u8>, Vec<u8>), XferError> {
    let start = Instant::now();
    let mut previous_can = false;
    let mut ignored = Vec::new();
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
            return Ok((Some(byte[0]), ignored));
        }
        if ignored.len() < 64 {
            ignored.push(byte[0]);
        }
    }
    check_cancel(t, cancel)?;
    Ok((None, ignored))
}

/// 重发前清空接收缓冲中的残留字节（如重复 NAK 或杂讯），防止刚发出新包就误读旧应答。
fn drain_rx(t: &mut dyn Transport, cancel: &AtomicBool) -> Result<(), XferError> {
    let mut buf = [0u8; 64];
    let mut drained = 0usize;
    while drained < 4096 {
        check_cancel(t, cancel)?;
        let n = t.read(&mut buf)?;
        if n == 0 {
            break;
        }
        drained += n;
    }
    Ok(())
}

const REWIND_AFTER_NAKS: usize = 3;
const ACK_TIMEOUT: Duration = Duration::from_secs(10);

impl FileTransfer for Xmodem1k {
    fn send(
        &mut self,
        t: &mut dyn Transport,
        data: &[u8],
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Progress),
        inject: &mut dyn FnMut() -> Option<Vec<u8>>,
        step: &mut dyn FnMut(String),
    ) -> Result<(), XferError> {
        t.set_timeout(Duration::from_millis(10))?;
        let size = self.block_size.bytes();
        let header = self.block_size.header();
        let total_blocks = data.len().div_ceil(size);

        // 1. 等待设备发送 'C' 后再开始按包顺序发送
        step(format!(
            "等待设备发送 'C' 握手（共 {total_blocks} 包，{size} 字节/包）…"
        ));
        wait_for_handshake_c(t, cancel, step)?;

        // 2. 严格按所选块大小（128 或 1024 字节）顺序发送，不回退块大小，不设重试次数上限；
        //    当前包连续收到多次 NAK 时，尝试回退重发前一个序号的包以恢复同步。
        let mut block_idx = 0usize;
        let mut max_block_idx = 0usize;
        while block_idx < total_blocks {
            max_block_idx = max_block_idx.max(block_idx);
            let offset = block_idx * size;
            let count = size.min(data.len() - offset);
            let seq = block_idx + 1;
            let block = (seq & 0xff) as u8;
            let mut frame = Vec::with_capacity(size + 5);
            frame.extend([header, block, !block]);
            frame.extend_from_slice(&data[offset..offset + count]);
            frame.resize(size + 3, 0x1a);
            frame.extend(crc16_xmodem(&frame[3..]).to_be_bytes());

            let mut attempt = 0usize;
            let mut consecutive_naks = 0usize;
            let mut rewound = false;
            loop {
                check_cancel(t, cancel)?;
                attempt += 1;
                if attempt == 1 {
                    step(format!(
                        "第 {seq}/{total_blocks} 包 (blk={block})：正在写入 {} 字节…",
                        frame.len()
                    ));
                } else {
                    drain_rx(t, cancel)?;
                    step(format!(
                        "第 {seq}/{total_blocks} 包 (blk={block})：第 {} 次重发，正在写入 {} 字节…",
                        attempt - 1,
                        frame.len()
                    ));
                }
                t.write_all(&frame)?;
                step(format!(
                    "第 {seq}/{total_blocks} 包 (blk={block})：已写入，等待 ACK/NAK…"
                ));
                let (reply, ignored) = response(t, cancel, &[ACK, NAK], ACK_TIMEOUT)?;
                if !ignored.is_empty() {
                    step(format!(
                        "第 {seq}/{total_blocks} 包等待应答期间收到其他字节：{}",
                        format_bytes_preview(&ignored)
                    ));
                }
                match reply {
                    Some(ACK) => {
                        step(format!(
                            "第 {seq}/{total_blocks} 包 (blk={block})：收到 ACK (0x06)"
                        ));
                        break;
                    }
                    Some(NAK) => {
                        consecutive_naks += 1;
                        if consecutive_naks >= REWIND_AFTER_NAKS
                            && block_idx > 0
                            && block_idx == max_block_idx
                        {
                            let prev_seq = seq - 1;
                            let prev_block = (prev_seq & 0xff) as u8;
                            step(format!(
                                "第 {seq}/{total_blocks} 包 (blk={block}) 连续收到 {consecutive_naks} 次 NAK，尝试回退重发前一包（第 {prev_seq}/{total_blocks} 包，blk={prev_block}）"
                            ));
                            drain_rx(t, cancel)?;
                            block_idx -= 1;
                            rewound = true;
                            break;
                        }
                        step(format!(
                            "第 {seq}/{total_blocks} 包 (blk={block})：收到 NAK (0x15)，准备重发"
                        ));
                    }
                    None => {
                        consecutive_naks = 0;
                        step(format!(
                            "第 {seq}/{total_blocks} 包 (blk={block})：等待应答超时 ({}s)，准备重发",
                            ACK_TIMEOUT.as_secs()
                        ));
                    }
                    _ => {}
                }
            }
            if rewound {
                continue;
            }
            block_idx += 1;
            let sent = (block_idx * size).min(data.len());
            progress(Progress {
                sent,
                total: data.len(),
            });
            drain_injections(t, cancel, inject)?;
        }

        // 3. 发送 EOT 结束传输，同样不设重试次数上限
        let mut eot_attempt = 0usize;
        loop {
            check_cancel(t, cancel)?;
            eot_attempt += 1;
            if eot_attempt == 1 {
                step("所有数据包已发完，发送 EOT (0x04)，等待 ACK…".into());
            } else {
                drain_rx(t, cancel)?;
                step(format!(
                    "第 {} 次重发 EOT (0x04)，等待 ACK…",
                    eot_attempt - 1
                ));
            }
            t.write_all(&[EOT])?;
            let (reply, ignored) = response(t, cancel, &[ACK, NAK], ACK_TIMEOUT)?;
            if !ignored.is_empty() {
                step(format!(
                    "等待 EOT 应答期间收到其他字节：{}",
                    format_bytes_preview(&ignored)
                ));
            }
            match reply {
                Some(ACK) => {
                    step("收到 EOT ACK (0x06)，传输完成".into());
                    return Ok(());
                }
                Some(NAK) => step("EOT 收到 NAK (0x15)，准备重发".into()),
                None => step(format!(
                    "等待 EOT 应答超时 ({}s)，准备重发",
                    ACK_TIMEOUT.as_secs()
                )),
                _ => {}
            }
        }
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
    fn full_transfer_1024_keeps_1024_without_fallback() {
        // 首包连续 4 次 NAK 也不回退 128 字节；尾包不足 1024 字节仍用 STX 1024 字节块填充 0x1A
        let mut t = MockTransport::scripted(
            b"C",
            [
                vec![NAK],
                vec![NAK],
                vec![NAK],
                vec![NAK],
                vec![ACK],
                vec![ACK],
                vec![NAK],
                vec![ACK],
            ],
        );
        let mut progress = Vec::new();
        let mut steps = Vec::new();
        Xmodem1k::new(BlockSize::B1024)
            .send(
                &mut t,
                &[42; 1030],
                &AtomicBool::new(false),
                &mut |p| progress.push(p.sent),
                &mut || None,
                &mut |s| steps.push(s),
            )
            .unwrap();
        let writes = t.capture().writes();
        // 5 次首包（4 NAK + 1 ACK）均为 STX 1024 字节块
        assert!(writes[..5]
            .iter()
            .all(|w| w.len() == 1029 && &w[..3] == &[STX, 1, 254]));
        // 尾包同样保持 STX 1024 字节块，第 6 字节后填充 0x1A
        assert_eq!(writes[5].len(), 1029);
        assert_eq!(&writes[5][..3], &[STX, 2, 253]);
        assert_eq!(writes[5][9], 0x1a);
        assert_eq!(writes[6..], [vec![EOT], vec![EOT]]);
        assert_eq!(progress, [1024, 1030]);
        assert!(steps.iter().any(|s| s.contains("收到设备握手 'C'")));
        assert!(steps.iter().any(|s| s.contains("收到 NAK")));
        assert!(steps.iter().any(|s| s.contains("传输完成")));
    }
    #[test]
    fn full_transfer_128_always_uses_128_byte_blocks() {
        let mut t = MockTransport::scripted(b"C", [vec![ACK], vec![ACK], vec![ACK], vec![ACK]]);
        let mut progress = Vec::new();
        Xmodem1k::new(BlockSize::B128)
            .send(
                &mut t,
                &[7; 300],
                &AtomicBool::new(false),
                &mut |p| progress.push(p.sent),
                &mut || None,
                &mut |_| {},
            )
            .unwrap();
        let writes = t.capture().writes();
        assert_eq!(writes.len(), 4);
        assert_eq!(writes[0].len(), 133);
        assert_eq!(&writes[0][..3], &[SOH, 1, 254]);
        assert_eq!(writes[1].len(), 133);
        assert_eq!(&writes[1][..3], &[SOH, 2, 253]);
        assert_eq!(writes[2].len(), 133);
        assert_eq!(&writes[2][..3], &[SOH, 3, 252]);
        assert_eq!(writes[2][3 + 44], 0x1a);
        assert_eq!(writes[3], vec![EOT]);
        assert_eq!(progress, [128, 256, 300]);
    }
    #[test]
    fn waits_for_c_ignoring_noise_and_nak_before_start() {
        let mut t = MockTransport::scripted(b"boot...\r\n\x15readyC", [vec![ACK], vec![ACK]]);
        Xmodem1k::new(BlockSize::B128)
            .send(
                &mut t,
                b"hi",
                &AtomicBool::new(false),
                &mut |_| {},
                &mut || None,
                &mut |_| {},
            )
            .unwrap();
        let frame = &t.capture().writes()[0];
        assert_eq!(frame.len(), 133);
        assert_eq!(&frame[..3], &[SOH, 1, 254]);
        let expected_crc = crc16_xmodem(&frame[3..131]).to_be_bytes();
        assert_eq!(&frame[131..133], &expected_crc);
    }
    #[test]
    fn nak_retransmits_without_retry_limit() {
        // 连续 15 次 NAK（超过原 10 次限制）后收到 ACK，仍应成功完成
        let mut replies = vec![vec![NAK]; 15];
        replies.push(vec![ACK]);
        replies.push(vec![ACK]);
        let mut t = MockTransport::scripted(b"C", replies);
        Xmodem1k::new(BlockSize::B128)
            .send(
                &mut t,
                &[1; 128],
                &AtomicBool::new(false),
                &mut |_| {},
                &mut || None,
                &mut |_| {},
            )
            .unwrap();
        let writes = t.capture().writes();
        assert_eq!(writes.len(), 17);
        assert!(writes[..16].iter().all(|w| w == &writes[0]));
        assert_eq!(writes[16], vec![EOT]);
    }
    #[test]
    fn remote_cancel() {
        let mut t = MockTransport::scripted(b"C", [vec![CAN, CAN]]);
        assert!(matches!(
            Xmodem1k::default().send(
                &mut t,
                b"x",
                &AtomicBool::new(false),
                &mut |_| {},
                &mut || None,
                &mut |_| {},
            ),
            Err(XferError::RemoteCancelled)
        ));
    }
    #[test]
    fn local_cancel() {
        let mut t = MockTransport::default();
        assert!(matches!(
            Xmodem1k::default().send(
                &mut t,
                b"x",
                &AtomicBool::new(true),
                &mut |_| {},
                &mut || None,
                &mut |_| {},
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
        Xmodem1k::new(BlockSize::B1024)
            .send(
                &mut t,
                &[5; 1030],
                &AtomicBool::new(false),
                &mut |_| {},
                &mut || sends.next(),
                &mut |_| {},
            )
            .unwrap();
        let writes = t.capture().writes();
        assert_eq!(writes[0][0], STX);
        assert_eq!(writes[1..3], [b"one", b"two"]);
        assert_eq!(writes[3][0], STX);
    }
    #[test]
    fn rewinds_to_previous_block_after_repeated_naks() {
        // 第 1、2 包 ACK；第 3 包连续 3 次 NAK -> 回退重发第 2 包 -> ACK -> 再发第 3 包 -> ACK -> EOT ACK
        let mut t = MockTransport::scripted(
            b"C",
            [
                vec![ACK],
                vec![ACK],
                vec![NAK],
                vec![NAK],
                vec![NAK],
                vec![ACK],
                vec![ACK],
                vec![ACK],
            ],
        );
        let mut steps = Vec::new();
        Xmodem1k::new(BlockSize::B128)
            .send(
                &mut t,
                &[9; 300],
                &AtomicBool::new(false),
                &mut |_| {},
                &mut || None,
                &mut |s| steps.push(s),
            )
            .unwrap();
        let writes = t.capture().writes();
        let seqs: Vec<u8> = writes[..7].iter().map(|w| w[1]).collect();
        assert_eq!(seqs, [1, 2, 3, 3, 3, 2, 3]);
        assert_eq!(writes[7], vec![EOT]);
        assert!(steps.iter().any(|s| s.contains("回退重发前一包")));
    }
}
