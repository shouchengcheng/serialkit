use crate::{
    config::{unescape, QuickButton, QuickMode},
    protocol::xmodem::BlockSize,
};
use regex::Regex;
use std::time::Duration;

pub const DEFAULT_CALIBRATION_UPGRADE_DSL: &str = r#"# 校准进入 + 固件升级
send "AT#ATECAL -S\r\n"
expect /Enter into Calibration Mode[\s\S]*?PRODUCT\s+\d+[\s\S]*?VERSION\s+\d+/ interval=300
send "AT#UpdateFW\r\n"
xmodem block=1024
send "AT#Reboot\r\n"
"#;

pub fn default_calibration_button() -> QuickButton {
    QuickButton {
        label: "校准升级".into(),
        mode: QuickMode::Workflow,
        workflow: DEFAULT_CALIBRATION_UPGRADE_DSL.into(),
        ..QuickButton::default()
    }
}

pub const EXPECT_WINDOW_LIMIT: usize = 64 * 1024;

#[derive(Debug)]
pub enum WorkflowStep {
    Send(Vec<u8>),
    Delay(Duration),
    Expect {
        pattern: String,
        regex: Regex,
        interval: Option<Duration>,
        timeout: Option<Duration>,
    },
    Xmodem {
        block_size: BlockSize,
    },
}

impl PartialEq for WorkflowStep {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Send(a), Self::Send(b)) => a == b,
            (Self::Delay(a), Self::Delay(b)) => a == b,
            (
                Self::Expect {
                    pattern: pa,
                    interval: ia,
                    timeout: ta,
                    ..
                },
                Self::Expect {
                    pattern: pb,
                    interval: ib,
                    timeout: tb,
                    ..
                },
            ) => pa == pb && ia == ib && ta == tb,
            (Self::Xmodem { block_size: a }, Self::Xmodem { block_size: b }) => a == b,
            _ => false,
        }
    }
}

impl Eq for WorkflowStep {}

pub fn needs_firmware(steps: &[WorkflowStep]) -> bool {
    steps
        .iter()
        .any(|step| matches!(step, WorkflowStep::Xmodem { .. }))
}

pub fn parse(text: &str) -> Result<Vec<WorkflowStep>, String> {
    let mut steps = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let step = parse_line(trimmed).map_err(|e| format!("第 {} 行：{e}", index + 1))?;
        steps.push(step);
    }
    Ok(steps)
}

fn parse_line(line: &str) -> Result<WorkflowStep, String> {
    if let Some(rest) = strip_keyword(line, "send") {
        return parse_send(rest);
    }
    if let Some(rest) = strip_keyword(line, "delay") {
        return parse_delay(rest);
    }
    if let Some(rest) = strip_keyword(line, "expect") {
        return parse_expect(rest);
    }
    if let Some(rest) = strip_keyword(line, "xmodem") {
        return parse_xmodem(rest);
    }
    unescape(line).map(WorkflowStep::Send)
}

fn strip_keyword<'a>(line: &'a str, keyword: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(keyword)?;
    if rest.is_empty() {
        return Some("");
    }
    rest.strip_prefix(|c: char| c.is_whitespace())
}

fn parse_send(rest: &str) -> Result<WorkflowStep, String> {
    let rest = rest.trim();
    if rest.is_empty() {
        return Err("send 需要引号字符串，例如 send \"AT\\r\\n\"".into());
    }
    let bytes = if rest.starts_with('"') {
        unescape_quoted(rest)?
    } else {
        unescape(rest)?
    };
    if bytes.is_empty() {
        return Err("send 内容不能为空".into());
    }
    Ok(WorkflowStep::Send(bytes))
}

fn unescape_quoted(text: &str) -> Result<Vec<u8>, String> {
    let mut chars = text.chars();
    if chars.next() != Some('"') {
        return Err("send 字符串必须以 \" 开头".into());
    }
    let mut raw = String::new();
    while let Some(c) = chars.next() {
        if c == '"' {
            if chars.next().is_some() {
                return Err("send 引号字符串后不能有多余内容".into());
            }
            return unescape(&raw);
        }
        if c == '\\' {
            match chars.next() {
                Some(next) => {
                    raw.push('\\');
                    raw.push(next);
                }
                None => return Err("send 字符串未闭合".into()),
            }
        } else {
            raw.push(c);
        }
    }
    Err("send 字符串未闭合".into())
}

fn parse_delay(rest: &str) -> Result<WorkflowStep, String> {
    let mut words = rest.split_whitespace();
    words
        .next()
        .and_then(|word| word.parse::<u64>().ok())
        .filter(|_| words.next().is_none())
        .map(|ms| WorkflowStep::Delay(Duration::from_millis(ms)))
        .ok_or_else(|| "delay 需要一个非负的毫秒数".into())
}

fn parse_expect(rest: &str) -> Result<WorkflowStep, String> {
    let rest = rest.trim();
    if !rest.starts_with('/') {
        return Err("expect 需要 /正则/ 形式".into());
    }
    let body = &rest[1..];
    let end = body
        .find('/')
        .ok_or_else(|| "expect 正则缺少结束 /".to_owned())?;
    let pattern = body[..end].to_owned();
    if pattern.is_empty() {
        return Err("expect 正则不能为空".into());
    }
    let mut interval = None;
    let mut timeout = None;
    for part in body[end + 1..].split_whitespace() {
        let (key, value) = part
            .split_once('=')
            .ok_or_else(|| format!("expect 参数无效：{part}"))?;
        let ms = value
            .parse::<u64>()
            .map_err(|_| format!("expect 参数 {key} 需要非负毫秒数"))?;
        match key {
            "interval" => interval = Some(Duration::from_millis(ms)),
            "timeout" => timeout = Some(Duration::from_millis(ms)),
            other => return Err(format!("不支持的 expect 参数：{other}")),
        }
    }
    let regex = Regex::new(&pattern).map_err(|e| format!("正则无效：{e}"))?;
    Ok(WorkflowStep::Expect {
        pattern,
        regex,
        interval,
        timeout,
    })
}

fn parse_xmodem(rest: &str) -> Result<WorkflowStep, String> {
    let mut block_size = BlockSize::B1024;
    for part in rest.split_whitespace() {
        let (key, value) = part
            .split_once('=')
            .ok_or_else(|| format!("xmodem 参数无效：{part}"))?;
        if key != "block" {
            return Err(format!("不支持的 xmodem 参数：{key}"));
        }
        block_size = match value {
            "128" => BlockSize::B128,
            "1024" => BlockSize::B1024,
            other => return Err(format!("xmodem block 仅支持 128 或 1024，收到 {other}")),
        };
    }
    Ok(WorkflowStep::Xmodem { block_size })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_calibration_workflow() {
        let steps = parse(DEFAULT_CALIBRATION_UPGRADE_DSL).unwrap();
        assert_eq!(
            steps,
            [
                WorkflowStep::Send(b"AT#ATECAL -S\r\n".to_vec()),
                WorkflowStep::Expect {
                    pattern:
                        r"Enter into Calibration Mode[\s\S]*?PRODUCT\s+\d+[\s\S]*?VERSION\s+\d+"
                            .into(),
                    regex: Regex::new(
                        r"Enter into Calibration Mode[\s\S]*?PRODUCT\s+\d+[\s\S]*?VERSION\s+\d+"
                    )
                    .unwrap(),
                    interval: Some(Duration::from_millis(300)),
                    timeout: None,
                },
                WorkflowStep::Send(b"AT#UpdateFW\r\n".to_vec()),
                WorkflowStep::Xmodem {
                    block_size: BlockSize::B1024
                },
                WorkflowStep::Send(b"AT#Reboot\r\n".to_vec()),
            ]
        );
        assert!(needs_firmware(&steps));
    }

    #[test]
    fn bare_send_delay_and_errors() {
        assert_eq!(
            parse(" # note\r\nAT\\r\\n\r\ndelay 500\n\n\\x41").unwrap(),
            [
                WorkflowStep::Send(b"AT\r\n".to_vec()),
                WorkflowStep::Delay(Duration::from_millis(500)),
                WorkflowStep::Send(b"A".to_vec())
            ]
        );
        assert!(parse("expect //").unwrap_err().contains("不能为空"));
        assert!(parse("expect /abc").unwrap_err().contains("结束"));
        assert!(parse("expect /(unclosed/")
            .unwrap_err()
            .contains("正则无效"));
        assert!(parse("xmodem block=512")
            .unwrap_err()
            .contains("128 或 1024"));
        assert!(parse(r#"send "AT"#).unwrap_err().contains("未闭合"));
    }

    #[test]
    fn expect_options_and_xmodem_block() {
        let steps = parse("expect /OK/ timeout=30 interval=10\nxmodem block=128").unwrap();
        assert_eq!(
            steps,
            [
                WorkflowStep::Expect {
                    pattern: "OK".into(),
                    regex: Regex::new("OK").unwrap(),
                    interval: Some(Duration::from_millis(10)),
                    timeout: Some(Duration::from_millis(30)),
                },
                WorkflowStep::Xmodem {
                    block_size: BlockSize::B128
                },
            ]
        );
    }
}
