use crate::config::unescape;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum ScriptStep {
    Send(Vec<u8>),
    Delay(Duration),
}

pub fn parse(text: &str) -> Result<Vec<ScriptStep>, String> {
    let mut steps = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut words = trimmed.split_whitespace();
        let step = if words.next() == Some("delay") {
            words
                .next()
                .and_then(|word| word.parse::<u64>().ok())
                .filter(|_| words.next().is_none())
                .map(|ms| ScriptStep::Delay(Duration::from_millis(ms)))
                .ok_or_else(|| "delay 需要一个非负的毫秒数".to_owned())
        } else {
            unescape(line).map(ScriptStep::Send)
        };
        steps.push(step.map_err(|e| format!("第 {} 行：{e}", index + 1))?);
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_delays_and_comments() {
        assert_eq!(
            parse(" # note\r\n AT\\r\\n\r\ndelay 500\n\n\\x41").unwrap(),
            [
                ScriptStep::Send(b" AT\r\n".to_vec()),
                ScriptStep::Delay(Duration::from_millis(500)),
                ScriptStep::Send(b"A".to_vec())
            ]
        );
        assert!(parse("# note\ndelay -1").unwrap_err().contains("第 2 行"));
        assert!(parse("delay 5 0").is_err());
        assert!(parse(r"\x4").is_err());
    }
}
