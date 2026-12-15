use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

macro_rules! choices {
    ($name:ident, $default:ident $(, $other:ident)*) => {
        #[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
        pub enum $name { #[default] $default, $($other),* }
        impl $name { pub const ALL: &'static [Self] = &[Self::$default, $(Self::$other),*]; }
    };
}
choices!(DataBits, Eight, Five, Six, Seven);
choices!(StopBits, One, Two);
choices!(Parity, None, Odd, Even);
choices!(FlowControl, None, Software, Hardware);
choices!(PayloadFormat, Text, Hex);
choices!(QuickMode, Once, Workflow);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PortConfig {
    pub port_name: String,
    pub baud: u32,
    pub data_bits: DataBits,
    pub stop_bits: StopBits,
    pub parity: Parity,
    pub flow_control: FlowControl,
}
impl Default for PortConfig {
    fn default() -> Self {
        Self {
            port_name: String::new(),
            baud: 115_200,
            data_bits: DataBits::Eight,
            stop_bits: StopBits::One,
            parity: Parity::None,
            flow_control: FlowControl::None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogConfig {
    /// 日志目录；保留 TOML 键名 `path` 以兼容旧配置。
    pub path: PathBuf,
    #[serde(default = "default_log_tx")]
    pub log_tx: bool,
}
fn default_log_tx() -> bool {
    true
}
impl Default for LogConfig {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            log_tx: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickButton {
    pub label: String,
    pub mode: QuickMode,
    pub payload: String,
    pub format: PayloadFormat,
    pub append_crlf: bool,
    pub workflow: String,
    pub target: Option<String>,
}
impl QuickButton {
    /// 文本格式支持反斜杠转义：`\r \n \t \0 \\ \" \' \xHH`。
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        let mut bytes = match self.format {
            PayloadFormat::Text => unescape(&self.payload)?,
            PayloadFormat::Hex => {
                crate::view::parse_hex(&self.payload).map_err(|e| e.to_string())?
            }
        };
        if self.append_crlf {
            bytes.extend_from_slice(b"\r\n");
        }
        Ok(bytes)
    }
}

pub fn unescape(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        match chars.next() {
            Some('r') => out.push(b'\r'),
            Some('n') => out.push(b'\n'),
            Some('t') => out.push(b'\t'),
            Some('0') => out.push(0),
            Some('\\') => out.push(b'\\'),
            Some('"') => out.push(b'"'),
            Some('\'') => out.push(b'\''),
            Some('x') => {
                let hex: String = chars.by_ref().take(2).collect();
                let v = (hex.len() == 2)
                    .then(|| u8::from_str_radix(&hex, 16).ok())
                    .flatten()
                    .ok_or_else(|| format!("转义 \\x 后需要两位十六进制：\\x{hex}"))?;
                out.push(v);
            }
            Some(o) => return Err(format!("不支持的转义：\\{o}")),
            None => return Err("末尾多了一个反斜杠".into()),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod escape_tests {
    use super::unescape;
    #[test]
    fn escapes() {
        assert_eq!(unescape(r"AT\r\n").unwrap(), b"AT\r\n");
        assert_eq!(unescape(r"\x41\x0a\\\0中").unwrap(), "A\n\\\0中".as_bytes());
        assert!(unescape(r"\q").is_err());
        assert!(unescape(r"\x4").is_err());
        assert!(unescape("a\\").is_err());
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionConfig {
    pub port: PortConfig,
    pub log: Option<LogConfig>,
    pub auto_reconnect: bool,
    pub script: String,
}
impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            port: PortConfig::default(),
            log: None,
            auto_reconnect: true,
            script: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub sessions: Vec<SessionConfig>,
    pub quick_buttons: Vec<QuickButton>,
}

impl AppConfig {
    pub fn path() -> io::Result<PathBuf> {
        let user_dir = if cfg!(windows) {
            env::var_os("APPDATA").map(PathBuf::from)
        } else if cfg!(target_os = "macos") {
            env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"))
        } else {
            env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        };
        if let Some(dir) = user_dir.filter(|p| p.is_absolute()) {
            return Ok(dir.join("serialkit/config.toml"));
        }
        Ok(env::current_exe()?.with_file_name("serialkit.toml"))
    }
    pub fn load(path: &Path) -> io::Result<(Self, bool)> {
        match fs::read_to_string(path) {
            Ok(s) => toml::from_str(&s)
                .map(|cfg| (cfg, false))
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
            // First run: caller should seed defaults and persist.
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((Self::default(), true)),
            Err(e) => Err(e),
        }
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_session_defaults() {
        let cfg: SessionConfig =
            toml::from_str("[log]\npath = 'old.log'\nmax_size_mb = 5").unwrap();
        assert!(cfg.auto_reconnect);
        assert!(cfg.script.is_empty());
        let log = cfg.log.unwrap();
        assert_eq!(log.path, Path::new("old.log"));
        assert!(log.log_tx);
    }
    #[test]
    fn config_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("sub/settings.toml");
        let (missing, first_run) = AppConfig::load(&path).unwrap();
        assert!(first_run);
        assert!(missing.quick_buttons.is_empty());
        let cfg = AppConfig {
            sessions: vec![SessionConfig {
                port: PortConfig {
                    port_name: "COM3".into(),
                    ..PortConfig::default()
                },
                log: Some(LogConfig {
                    path: "logs/device".into(),
                    log_tx: false,
                }),
                auto_reconnect: false,
                script: "hello\ndelay 500".into(),
            }],
            quick_buttons: vec![QuickButton {
                label: "测试".into(),
                payload: "A0".into(),
                format: PayloadFormat::Hex,
                target: Some("COM3".into()),
                append_crlf: true,
                ..QuickButton::default()
            }],
        };
        cfg.save(&path).unwrap();
        let (loaded, first_run) = AppConfig::load(&path).unwrap();
        assert!(!first_run);
        assert_eq!(loaded, cfg);
        assert!(!fs::read_to_string(path).unwrap().contains("max_size_mb"));
    }

    #[test]
    fn empty_saved_list_is_not_marked_first_run() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("settings.toml");
        AppConfig::default().save(&path).unwrap();
        let (cfg, first_run) = AppConfig::load(&path).unwrap();
        assert!(!first_run);
        assert!(cfg.quick_buttons.is_empty());
    }

    #[test]
    fn legacy_quick_button_defaults_to_once() {
        let button: QuickButton = toml::from_str(
            r#"
label = "旧按钮"
payload = "AT\r\n"
"#,
        )
        .unwrap();
        assert_eq!(button.mode, QuickMode::Once);
        assert!(button.workflow.is_empty());
    }
}
