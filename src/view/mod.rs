use std::{
    collections::VecDeque,
    fmt::{self, Write},
};

pub const DEFAULT_CAPACITY: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DisplayMode {
    #[default]
    Text,
    Hex,
}

pub fn format_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(3));
    for (i, b) in bytes.iter().enumerate() {
        if i != 0 {
            out.push(' ');
        }
        let _ = write!(out, "{b:02X}");
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HexError;
impl fmt::Display for HexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HEX 需要完整的两位十六进制字节，可用空白分隔或加 0x 前缀")
    }
}
impl std::error::Error for HexError {}

pub fn parse_hex(text: &str) -> Result<Vec<u8>, HexError> {
    let mut chars = text.chars().filter(|c| !c.is_whitespace()).peekable();
    let mut out = Vec::new();
    while let Some(mut hi) = chars.next() {
        if hi == '0' && matches!(chars.peek(), Some('x' | 'X')) {
            chars.next();
            hi = chars.next().ok_or(HexError)?;
        }
        let hi = hi.to_digit(16).ok_or(HexError)?;
        let lo = chars.next().and_then(|c| c.to_digit(16)).ok_or(HexError)?;
        out.push((hi * 16 + lo) as u8);
    }
    Ok(out)
}

pub struct RxBuffer {
    bytes: VecDeque<u8>,
    // Absolute offsets for hard newlines and bounded soft wraps.
    ends: VecDeque<usize>,
    start: usize,
    end: usize,
    line_start: usize,
    capacity: usize,
}
impl Default for RxBuffer {
    fn default() -> Self {
        Self::new(DEFAULT_CAPACITY)
    }
}
impl RxBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            bytes: VecDeque::new(),
            ends: VecDeque::new(),
            start: 0,
            end: 0,
            line_start: 0,
            capacity,
        }
    }
    pub fn clear(&mut self) {
        self.bytes.clear();
        self.ends.clear();
        self.start = 0;
        self.end = 0;
        self.line_start = 0;
    }
    pub fn push(&mut self, data: &[u8]) {
        if self.capacity == 0 {
            return;
        }
        let data = if data.len() >= self.capacity {
            self.clear();
            &data[data.len() - self.capacity..]
        } else {
            data
        };
        let excess = (self.bytes.len() + data.len()).saturating_sub(self.capacity);
        self.bytes.drain(..excess);
        self.start += excess;
        while self.ends.front().is_some_and(|end| *end <= self.start) {
            self.ends.pop_front();
        }
        self.line_start = self.line_start.max(self.start);
        for &b in data {
            // Do not split a UTF-8 code point at a soft wrap boundary.
            if self.end - self.line_start >= 96 && b & 0xc0 != 0x80 && b != b'\n'
                || self.end - self.line_start >= 100
            {
                self.ends.push_back(self.end);
                self.line_start = self.end;
            }
            self.bytes.push_back(b);
            self.end += 1;
            if b == b'\n' {
                self.ends.push_back(self.end);
                self.line_start = self.end;
            }
        }
    }
    pub fn rows(&self, mode: DisplayMode) -> usize {
        match mode {
            DisplayMode::Hex => self.bytes.len().div_ceil(16),
            DisplayMode::Text => self.ends.len() + usize::from(self.end > self.line_start),
        }
    }
    pub fn row(&self, mode: DisplayMode, index: usize) -> String {
        if index >= self.rows(mode) {
            return String::new();
        }
        match mode {
            DisplayMode::Hex => {
                let start = index * 16;
                let bytes: Vec<_> = self
                    .bytes
                    .range(start..(start + 16).min(self.bytes.len()))
                    .copied()
                    .collect();
                format_hex(&bytes)
            }
            DisplayMode::Text => {
                let start = if index == 0 {
                    self.start
                } else {
                    self.ends[index - 1]
                };
                let end = self.ends.get(index).copied().unwrap_or(self.end);
                let bytes: Vec<_> = self
                    .bytes
                    .range(start - self.start..end - self.start)
                    .copied()
                    .collect();
                String::from_utf8_lossy(&bytes)
                    .trim_end_matches(['\r', '\n'])
                    .to_owned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex_parses_prefixes_spacing_and_rejects_bad_data() {
        assert_eq!(
            parse_hex("a b 0X00 0xff\n12").unwrap(),
            [0xab, 0, 255, 0x12]
        );
        assert!(parse_hex("0xF").is_err());
        assert!(parse_hex("GG").is_err());
    }
    #[test]
    fn ring_discards_oldest_and_clear_resets_rows() {
        let mut buf = RxBuffer::new(5);
        buf.push(b"ab\ncd");
        buf.push(b"ef");
        assert_eq!(buf.rows(DisplayMode::Text), 2);
        assert_eq!(buf.row(DisplayMode::Text, 1), "cdef");
        assert_eq!(buf.row(DisplayMode::Hex, 0), "0A 63 64 65 66");
        buf.clear();
        assert_eq!(buf.rows(DisplayMode::Text), 0);
    }
}
