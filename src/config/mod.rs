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
    pub payload: String,
    pub format: PayloadFormat,
    pub append_crlf: bool,
    pub target: Option<String>,
}
impl QuickButton {
    pub fn bytes(&self) -> Result<Vec<u8>, crate::view::HexError> {
        let mut bytes = match self.format {
            PayloadFormat::Text => self.payload.as_bytes().to_vec(),
            PayloadFormat::Hex => crate::view::parse_hex(&self.payload)?,
        };
        if self.append_crlf {
            bytes.extend_from_slice(b"\r\n");
        }
        Ok(bytes)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionConfig {
    pub port: PortConfig,
    pub log: Option<LogConfig>,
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
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(s) => toml::from_str(&s).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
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
    fn config_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("sub/settings.toml");
        assert_eq!(AppConfig::load(&path).unwrap(), AppConfig::default());
        let cfg = AppConfig {
            sessions: vec![SessionConfig {
                port: PortConfig {
                    port_name: "COM3".into(),
                    ..PortConfig::default()
                },
                log: Some(LogConfig {
                    path: "device.log".into(),
                    log_tx: false,
                }),
            }],
            quick_buttons: vec![QuickButton {
                label: "测试".into(),
                payload: "A0".into(),
                format: PayloadFormat::Hex,
                target: Some("COM3".into()),
                append_crlf: true,
            }],
        };
        cfg.save(&path).unwrap();
        assert_eq!(AppConfig::load(&path).unwrap(), cfg);
    }
}
