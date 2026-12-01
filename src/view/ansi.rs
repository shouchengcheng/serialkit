//! Small streaming CSI parser shared by the terminal and logger.

#[derive(Clone, Copy, Default)]
enum State {
    #[default]
    Text,
    Escape,
    Csi {
        number: Option<u16>,
        color: Option<u8>,
        valid: bool,
        skip: u8,
    },
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Parser {
    state: State,
    color: Option<u8>,
}

impl Parser {
    /// Returns the foreground (if any) and byte for visible input only.
    pub(crate) fn feed(&mut self, byte: u8) -> Option<(Option<u8>, u8)> {
        match self.state {
            State::Text if byte != 0x1b => return Some((self.color, byte)),
            State::Text => self.state = State::Escape,
            State::Escape if byte == b'[' => {
                self.state = State::Csi {
                    number: None,
                    color: self.color,
                    valid: true,
                    skip: 0,
                };
            }
            State::Escape | State::Csi { .. } if byte == 0x1b => self.state = State::Escape,
            State::Escape => {
                self.state = State::Text;
                if !(0x30..=0x7e).contains(&byte) {
                    return Some((self.color, byte));
                }
            }
            State::Csi {
                mut number,
                mut color,
                mut valid,
                mut skip,
            } => {
                match byte {
                    b'0'..=b'9' => {
                        number = Some(
                            number
                                .unwrap_or(0)
                                .saturating_mul(10)
                                .saturating_add(u16::from(byte - b'0')),
                        );
                    }
                    b';' => apply(number.take(), &mut color, &mut skip),
                    0x20..=0x3f => valid = false,
                    0x40..=0x7e => {
                        if byte == b'm' && valid {
                            apply(number, &mut color, &mut skip);
                            self.color = color;
                        }
                        self.state = State::Text;
                        return None;
                    }
                    _ => {
                        self.state = State::Text;
                        return Some((self.color, byte));
                    }
                }
                self.state = State::Csi {
                    number,
                    color,
                    valid,
                    skip,
                };
            }
        }
        None
    }
}

fn apply(number: Option<u16>, color: &mut Option<u8>, skip: &mut u8) {
    let number = number.unwrap_or(0);
    if *skip != 0 {
        *skip = match (*skip, number) {
            (4, 2) => 3,
            (4, 5) => 1,
            (4, _) => 0,
            (n, _) => n - 1,
        };
        return;
    }
    match number {
        0 | 39 => *color = None,
        30..=37 => *color = Some((number - 30) as u8),
        90..=97 => *color = Some((number - 90) as u8 + 8),
        // Ignore unsupported extended RGB/indexed colors, including their operands.
        38 | 48 | 58 => *skip = 4,
        _ => {}
    }
}

pub fn strip(bytes: &[u8]) -> Vec<u8> {
    let mut parser = Parser::default();
    bytes
        .iter()
        .filter_map(|&b| parser.feed(b).map(|(_, b)| b))
        .collect()
}

pub(super) fn spans(
    bytes: impl IntoIterator<Item = u8>,
    mut parser: Parser,
) -> Vec<(Option<u8>, String)> {
    let mut spans: Vec<(Option<u8>, Vec<u8>)> = Vec::new();
    for (color, byte) in bytes.into_iter().filter_map(|b| parser.feed(b)) {
        if let Some((_, text)) = spans.last_mut().filter(|(previous, _)| *previous == color) {
            text.push(byte);
        } else {
            spans.push((color, vec![byte]));
        }
    }
    while let Some((_, text)) = spans.last_mut() {
        while matches!(text.last(), Some(b'\r' | b'\n')) {
            text.pop();
        }
        if !text.is_empty() {
            break;
        }
        spans.pop();
    }
    spans
        .into_iter()
        .map(|(color, text)| (color, String::from_utf8_lossy(&text).into_owned()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_resets_and_strips_other_csi() {
        let text = b"a\x1b[1;31mb\x1b[2Kc\x1b[97md\x1b[38;5;39me\x1b[39mf\x1b[30mg\x1b[mh\x1b[1";
        assert_eq!(strip(text), b"abcdefgh");
        let result = spans(text.iter().copied(), Parser::default());
        assert_eq!(
            result
                .iter()
                .map(|(c, s)| (*c, s.as_str()))
                .collect::<Vec<_>>(),
            [
                (None, "a"),
                (Some(1), "bc"),
                (Some(15), "de"),
                (None, "f"),
                (Some(0), "g"),
                (None, "h")
            ]
        );
    }
}
