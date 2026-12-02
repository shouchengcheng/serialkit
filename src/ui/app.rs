use super::{
    quickbar::{Action, QuickBar},
    session_tab::{report, SessionTab},
};
use eframe::egui;
use serialkit::{
    config::{AppConfig, QuickButton, SessionConfig},
    session::{Command, SessionEvent, SessionId, SessionManager, SessionState},
};
use std::{fs, path::PathBuf};

pub struct SerialKit {
    cfg_path: Option<PathBuf>,
    tabs: Vec<SessionTab>,
    active: usize,
    quick_buttons: Vec<QuickButton>,
    quick_bar: QuickBar,
    show_quickbar: bool,
    manager: SessionManager,
    ports: Vec<String>,
    notice: String,
}

pub(super) fn refresh_ports(ports: &mut Vec<String>, notice: &mut String) {
    match serialport::available_ports() {
        Ok(list) => {
            *ports = list.into_iter().map(|p| p.port_name).collect();
            ports.sort_unstable();
        }
        Err(e) => *notice = format!("枚举串口失败：{e}"),
    }
}

fn install_fonts(ctx: &egui::Context) {
    let paths: &[&str] = if cfg!(windows) {
        &[r"C:\Windows\Fonts\msyh.ttc", r"C:\Windows\Fonts\simhei.ttf"]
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

impl SerialKit {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let mut notice = String::new();
        let cfg_path = AppConfig::path()
            .map_err(|e| {
                notice = format!("无法定位配置文件：{e}");
            })
            .ok();
        let mut cfg = cfg_path
            .as_deref()
            .and_then(|path| {
                AppConfig::load(path)
                    .map_err(|e| {
                        notice = format!("加载配置失败：{e}");
                    })
                    .ok()
            })
            .unwrap_or_default();
        if cfg.sessions.is_empty() {
            cfg.sessions.push(SessionConfig::default());
        }
        let mut ports = Vec::new();
        refresh_ports(&mut ports, &mut notice);
        Self {
            cfg_path,
            tabs: cfg.sessions.into_iter().map(SessionTab::new).collect(),
            active: 0,
            quick_buttons: cfg.quick_buttons,
            quick_bar: QuickBar::default(),
            show_quickbar: true,
            manager: SessionManager::new(move || ctx.request_repaint()),
            ports,
            notice,
        }
    }
    fn save_config(&mut self) {
        if let Some(path) = &self.cfg_path {
            let config = AppConfig {
                sessions: self.tabs.iter().map(|t| t.cfg.clone()).collect(),
                quick_buttons: self.quick_buttons.clone(),
            };
            if let Err(e) = config.save(path) {
                self.notice = format!("保存配置失败：{e}");
            }
        }
    }
    fn tab(&mut self, id: SessionId) -> Option<&mut SessionTab> {
        self.tabs.iter_mut().find(|tab| tab.id == Some(id))
    }
    fn events(&mut self) {
        // The worker wakes egui after sending; no animation or idle polling.
        while let Some(event) = self.manager.try_event() {
            match event {
                SessionEvent::Rx { id, data, ts } => {
                    if let Some(tab) = self.tab(id) {
                        tab.rx.push_at(&data, ts);
                    }
                }
                SessionEvent::Transfer { id, progress } => {
                    if let Some(tab) = self.tab(id) {
                        tab.transfer.progress(progress);
                    }
                }
                SessionEvent::TransferDone { id } => {
                    if let Some(tab) = self.tab(id) {
                        tab.transfer.finish("传输完成".into());
                    }
                    self.notice = "传输完成".into();
                }
                SessionEvent::TransferFailed { id, msg } => {
                    if let Some(tab) = self.tab(id) {
                        tab.transfer.finish(msg.clone());
                    }
                    self.notice = format!("传输未完成：{msg}");
                }
                SessionEvent::LogChanged { id, enabled } => {
                    if let Some(tab) = self.tab(id) {
                        tab.logging = enabled;
                    }
                }
                SessionEvent::Closed { id } => {
                    if let Some(tab) = self.tab(id) {
                        tab.id = None;
                        tab.logging = false;
                        tab.periodic = false;
                        tab.script.running = false;
                    }
                }
                SessionEvent::Reconnecting { msg, .. } => self.notice = msg,
                SessionEvent::Reconnected { .. } => self.notice = "已重连".into(),
                SessionEvent::ScriptRunning { id, running } => {
                    if let Some(tab) = self.tab(id) {
                        tab.script.running = running;
                    }
                }
                SessionEvent::Error { msg, .. } => self.notice = msg,
                SessionEvent::Opened { .. } | SessionEvent::Tx { .. } => {}
            }
        }
    }
    fn quick_send(&mut self, button: QuickButton) {
        let id = if let Some(target) = &button.target {
            self.tabs
                .iter()
                .filter_map(|tab| tab.id.map(|id| (&tab.cfg.port.port_name, id)))
                .find(|(port, _)| {
                    if cfg!(windows) {
                        port.eq_ignore_ascii_case(target)
                    } else {
                        *port == target
                    }
                })
                .map(|(_, id)| id)
        } else {
            self.tabs[self.active].id
        };
        let Some(id) = id else {
            self.notice = "快捷按钮的目标串口未打开".into();
            return;
        };
        let data = match button.bytes() {
            Ok(data) => data,
            Err(e) => {
                self.notice = e.to_string();
                return;
            }
        };
        match self.manager.state(id) {
            Some(SessionState::Transferring) => {
                report(
                    self.manager.route(id, Command::Send(data)),
                    &mut self.notice,
                );
                if self.notice.is_empty() {
                    self.notice = format!("已在传输块间插入快捷命令「{}」", button.label);
                }
            }
            Some(SessionState::Open) => report(
                self.manager.route(id, Command::Send(data)),
                &mut self.notice,
            ),
            _ => self.notice = "目标串口未就绪".into(),
        }
    }
}

impl eframe::App for SerialKit {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.events();
        let mut changed = false;
        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, tab) in self.tabs.iter().enumerate() {
                    let name = &tab.cfg.port.port_name;
                    let base = if name.is_empty() {
                        format!("会话 {}", i + 1)
                    } else {
                        name.clone()
                    };
                    let mut job = egui::text::LayoutJob::default();
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    let text_color = if self.active == i {
                        ui.visuals().strong_text_color()
                    } else {
                        ui.visuals().text_color()
                    };
                    job.append(
                        &base,
                        0.0,
                        egui::TextFormat::simple(font.clone(), text_color),
                    );
                    let badge = match tab.id.and_then(|id| self.manager.state(id)) {
                        Some(SessionState::Transferring) => {
                            Some((" ↑", egui::Color32::from_rgb(96, 156, 255)))
                        }
                        Some(SessionState::Open) => {
                            Some((" ●", egui::Color32::from_rgb(35, 185, 110)))
                        }
                        Some(SessionState::Reconnecting) => {
                            Some((" ⟳", egui::Color32::from_rgb(230, 165, 30)))
                        }
                        Some(_) => Some((" …", ui.visuals().weak_text_color())),
                        None => None,
                    };
                    if let Some((sym, color)) = badge {
                        job.append(sym, 0.0, egui::TextFormat::simple(font, color));
                    }
                    if ui.selectable_label(self.active == i, job).clicked() {
                        self.active = i;
                    }
                }
                ui.separator();
                if ui.button("＋ 新建会话").clicked() {
                    self.active = self.tabs.len();
                    self.tabs.push(SessionTab::new(SessionConfig::default()));
                    changed = true;
                }
                if ui
                    .add_enabled(
                        self.tabs[self.active].id.is_none() && self.tabs.len() > 1,
                        egui::Button::new("移除标签"),
                    )
                    .clicked()
                {
                    self.tabs.remove(self.active);
                    self.active = self.active.min(self.tabs.len() - 1);
                    changed = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let toggle_label = if self.show_quickbar {
                        "隐藏快捷栏 ▸"
                    } else {
                        "◂ 显示快捷栏"
                    };
                    if ui
                        .selectable_label(self.show_quickbar, toggle_label)
                        .clicked()
                    {
                        self.show_quickbar = !self.show_quickbar;
                    }
                });
            });
        });
        if self.show_quickbar {
            egui::SidePanel::right("quickbar")
                .resizable(true)
                .default_width(180.0)
                .min_width(130.0)
                .max_width(360.0)
                .show(ctx, |ui| {
                    match self.quick_bar.show(ui, &mut self.quick_buttons) {
                        Some(Action::Send(button)) => self.quick_send(button),
                        Some(Action::Changed) => changed = true,
                        None => {}
                    }
                });
        }
        egui::TopBottomPanel::bottom("notice").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if self.notice.is_empty() {
                    ui.label(egui::RichText::new("就绪").weak());
                } else {
                    ui.label(&self.notice);
                    if ui.small_button("✖").on_hover_text("清除提示").clicked() {
                        self.notice.clear();
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let summary = self.tabs[self.active].status_summary(&self.manager);
                    ui.label(egui::RichText::new(summary).small().weak());
                });
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.push_id(self.active, |ui| {
                changed |= self.tabs[self.active].show(
                    ui,
                    &mut self.manager,
                    &mut self.ports,
                    &mut self.notice,
                );
            });
        });
        if changed {
            self.save_config();
        }
    }
}
