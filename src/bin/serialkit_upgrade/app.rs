use eframe::egui;
use serde::{Deserialize, Serialize};
use serialkit::{
    config::PortConfig,
    session::{
        workflow::{self, needs_firmware},
        Command, SessionEvent, SessionId, SessionManager, SessionState,
    },
};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const BAUD_PRESETS: &[u32] = &[
    9600, 19200, 38400, 57600, 115_200, 230_400, 460_800, 921_600,
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
struct UpgradeConfig {
    port_name: String,
    baud: u32,
}

impl Default for UpgradeConfig {
    fn default() -> Self {
        Self {
            port_name: String::new(),
            baud: 115_200,
        }
    }
}

impl UpgradeConfig {
    fn path() -> PathBuf {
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
            return dir.join("serialkit/upgrade.toml");
        }
        env::current_exe()
            .ok()
            .map(|p| p.with_file_name("serialkit-upgrade.toml"))
            .unwrap_or_else(|| PathBuf::from("serialkit-upgrade.toml"))
    }

    fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save(&self, path: &Path) {
        let Ok(text) = toml::to_string_pretty(self) else {
            return;
        };
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, text);
    }
}

pub struct UpgradeApp {
    cfg_path: PathBuf,
    cfg: UpgradeConfig,
    ports: Vec<String>,
    port_combo_open: bool,
    manager: SessionManager,
    session: Option<SessionId>,
    workflow_running: bool,
    notice: String,
}

impl UpgradeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let cfg_path = UpgradeConfig::path();
        let cfg = UpgradeConfig::load(&cfg_path);
        let mut app = Self {
            cfg_path,
            cfg,
            ports: Vec::new(),
            port_combo_open: false,
            manager: SessionManager::new(move || ctx.request_repaint()),
            session: None,
            workflow_running: false,
            notice: String::new(),
        };
        app.refresh_ports();
        app
    }

    fn refresh_ports(&mut self) {
        match serialport::available_ports() {
            Ok(list) => {
                self.ports = list.into_iter().map(|p| p.port_name).collect();
                self.ports.sort_unstable();
                if self.cfg.port_name.is_empty() {
                    if let Some(first) = self.ports.first() {
                        self.cfg.port_name = first.clone();
                    }
                }
            }
            Err(e) => self.notice = format!("枚举串口失败：{e}"),
        }
    }

    fn save_cfg(&self) {
        self.cfg.save(&self.cfg_path);
    }

    fn port_config(&self) -> PortConfig {
        PortConfig {
            port_name: self.cfg.port_name.clone(),
            baud: self.cfg.baud,
            ..PortConfig::default()
        }
    }

    fn open_port(&mut self) {
        if self.session.is_some() {
            return;
        }
        if self.cfg.port_name.trim().is_empty() {
            self.notice = "请选择串口".into();
            return;
        }
        match self.manager.open_serial(self.port_config(), true) {
            Ok(id) => {
                self.session = Some(id);
                self.save_cfg();
                self.notice = format!("正在打开 {} @ {}…", self.cfg.port_name, self.cfg.baud);
            }
            Err(e) => self.notice = format!("打开失败：{e}"),
        }
    }

    fn close_port(&mut self) {
        if let Some(id) = self.session {
            let _ = self.manager.close(id);
            self.workflow_running = false;
            self.notice = "正在关闭串口…".into();
        }
    }

    fn run_or_stop_upgrade(&mut self) {
        let Some(id) = self.session else {
            self.notice = "请先打开串口".into();
            return;
        };
        if self.workflow_running {
            if let Err(e) = self.manager.route(id, Command::StopWorkflow) {
                self.notice = e.to_string();
            } else {
                self.notice = "已停止升级".into();
            }
            return;
        }
        if self.manager.state(id) != Some(SessionState::Open) {
            self.notice = "串口未就绪".into();
            return;
        }
        let steps = match workflow::parse(workflow::DEFAULT_CALIBRATION_UPGRADE_DSL) {
            Ok(steps) if !steps.is_empty() => steps,
            Ok(_) => {
                self.notice = "工作流为空".into();
                return;
            }
            Err(e) => {
                self.notice = e;
                return;
            }
        };
        let firmware = if needs_firmware(&steps) {
            match rfd::FileDialog::new().set_title("选择固件文件").pick_file() {
                Some(path) => Some(path),
                None => {
                    self.notice = "已取消选择固件".into();
                    return;
                }
            }
        } else {
            None
        };
        match self
            .manager
            .route(id, Command::RunWorkflow { steps, firmware })
        {
            Ok(()) => self.notice = "已启动校准升级".into(),
            Err(e) => self.notice = e.to_string(),
        }
    }

    fn poll_events(&mut self) {
        while let Some(event) = self.manager.try_event() {
            match event {
                SessionEvent::Opened { .. } => {
                    self.notice = format!("已连接 {} @ {}", self.cfg.port_name, self.cfg.baud);
                }
                SessionEvent::Closed { id } => {
                    if self.session == Some(id) {
                        self.session = None;
                        self.workflow_running = false;
                        self.notice = "串口已关闭".into();
                    }
                }
                SessionEvent::Reconnecting { msg, .. } => self.notice = msg,
                SessionEvent::Reconnected { .. } => self.notice = "已重连".into(),
                SessionEvent::WorkflowRunning { running, .. } => {
                    self.workflow_running = running;
                }
                SessionEvent::WorkflowStep { msg, .. } => {
                    self.notice = format!("升级：{msg}");
                }
                SessionEvent::WorkflowDone { .. } => {
                    self.notice = "升级完成".into();
                }
                SessionEvent::WorkflowFailed { msg, .. } => {
                    self.notice = format!("升级失败：{msg}");
                }
                SessionEvent::Transfer { progress, .. } => {
                    let pct = progress
                        .sent
                        .saturating_mul(100)
                        .checked_div(progress.total)
                        .unwrap_or(0)
                        .min(100);
                    self.notice = format!(
                        "升级：Xmodem 传输 {pct}%（{} / {} 字节）",
                        progress.sent, progress.total
                    );
                }
                SessionEvent::TransferStep { msg, .. } if self.workflow_running => {
                    self.notice = format!("升级：Xmodem · {msg}");
                }
                SessionEvent::Error { msg, .. } => self.notice = msg,
                _ => {}
            }
        }
    }
}

fn install_fonts(ctx: &egui::Context) {
    let paths: &[&str] = if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\msyh.ttf",
            r"C:\Windows\Fonts\simhei.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJKsc-Regular.otf",
        ]
    };
    if let Some(data) = paths.iter().find_map(|p| fs::read(p).ok()) {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("system-cjk".into(), egui::FontData::from_owned(data).into());
        for fallbacks in fonts.families.values_mut() {
            fallbacks.push("system-cjk".into());
        }
        ctx.set_fonts(fonts);
    }
}

impl eframe::App for UpgradeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events();
        let connected = self.session.is_some();
        let ready = self.session.and_then(|id| self.manager.state(id)) == Some(SessionState::Open);

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(8.0);
            ui.heading("串口升级");
            ui.label(
                egui::RichText::new("选择串口后打开，再点「校准升级」选择固件并自动执行")
                    .small()
                    .weak(),
            );
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.label("串口");
                ui.add_enabled_ui(!connected, |ui| {
                    let was_open = self.port_combo_open;
                    let ir = egui::ComboBox::from_id_salt("upgrade_port")
                        .selected_text(if self.cfg.port_name.is_empty() {
                            "请选择"
                        } else {
                            &self.cfg.port_name
                        })
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            // 下拉刚展开的当帧先枚举串口，保证列表是最新的。
                            if !was_open {
                                self.refresh_ports();
                            }
                            for port in self.ports.clone() {
                                ui.selectable_value(&mut self.cfg.port_name, port.clone(), port);
                            }
                        });
                    self.port_combo_open = ir.inner.is_some();
                });
                if ui
                    .add_enabled(!connected, egui::Button::new("刷新"))
                    .clicked()
                {
                    self.refresh_ports();
                }
            });
            if connected {
                self.port_combo_open = false;
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("波特率");
                ui.add_enabled_ui(!connected, |ui| {
                    egui::ComboBox::from_id_salt("upgrade_baud")
                        .selected_text(self.cfg.baud.to_string())
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for &baud in BAUD_PRESETS {
                                ui.selectable_value(&mut self.cfg.baud, baud, baud.to_string());
                            }
                        });
                });
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if connected {
                    if ui.button("关闭串口").clicked() {
                        self.close_port();
                    }
                } else if ui
                    .add_enabled(
                        !self.cfg.port_name.is_empty(),
                        egui::Button::new("打开串口"),
                    )
                    .clicked()
                {
                    self.open_port();
                }

                let upgrade_label = if self.workflow_running {
                    "停止"
                } else {
                    "校准升级"
                };
                if ui
                    .add_enabled(
                        ready || self.workflow_running,
                        egui::Button::new(upgrade_label).min_size(egui::vec2(120.0, 28.0)),
                    )
                    .clicked()
                {
                    self.run_or_stop_upgrade();
                }
            });

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(4.0);
            let color = if self.notice.contains("失败")
                || self.notice.contains("错误")
                || self.notice.contains("未就绪")
            {
                egui::Color32::from_rgb(180, 60, 60)
            } else if self.notice.contains("完成") || self.notice.contains("已连接") {
                egui::Color32::from_rgb(40, 140, 70)
            } else {
                ui.visuals().text_color()
            };
            ui.label(
                egui::RichText::new(if self.notice.is_empty() {
                    "就绪"
                } else {
                    &self.notice
                })
                .color(color),
            );
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_cfg();
        if let Some(id) = self.session.take() {
            let _ = self.manager.close(id);
        }
    }
}
