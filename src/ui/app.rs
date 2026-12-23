use super::{
    quickbar::{Action, QuickBar},
    session_tab::{report, SessionTab},
    theme::{self, Palette, ThemeMode},
};
use eframe::egui;
use serialkit::{
    config::{AppConfig, QuickButton, QuickMode, SessionConfig},
    session::{
        workflow::{self, needs_firmware},
        Command, SessionEvent, SessionId, SessionManager, SessionState,
    },
};
use std::{fs, path::PathBuf};

pub struct SerialKit {
    cfg_path: Option<PathBuf>,
    tabs: Vec<SessionTab>,
    active: usize,
    quick_buttons: Vec<QuickButton>,
    quick_bar: QuickBar,
    show_quickbar: bool,
    theme: ThemeMode,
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

impl SerialKit {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let theme = ThemeMode::default();
        theme::apply(&cc.egui_ctx, theme);
        let ctx = cc.egui_ctx.clone();
        let mut notice = String::new();
        let cfg_path = AppConfig::path()
            .map_err(|e| {
                notice = format!("无法定位配置文件：{e}");
            })
            .ok();
        let (mut cfg, first_run) = cfg_path
            .as_deref()
            .and_then(|path| {
                AppConfig::load(path)
                    .map_err(|e| {
                        notice = format!("加载配置失败：{e}");
                    })
                    .ok()
            })
            .unwrap_or_else(|| (AppConfig::default(), false));
        if cfg.sessions.is_empty() {
            cfg.sessions.push(SessionConfig::default());
        }
        let mut seeded = false;
        if first_run && cfg.quick_buttons.is_empty() {
            cfg.quick_buttons
                .push(workflow::default_calibration_button());
            seeded = true;
        }
        let mut ports = Vec::new();
        refresh_ports(&mut ports, &mut notice);
        let mut app = Self {
            cfg_path,
            tabs: cfg.sessions.into_iter().map(SessionTab::new).collect(),
            active: 0,
            quick_buttons: cfg.quick_buttons,
            quick_bar: QuickBar::default(),
            show_quickbar: true,
            theme,
            manager: SessionManager::new(move || ctx.request_repaint()),
            ports,
            notice,
        };
        if seeded {
            app.save_config();
        }
        app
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
                    let workflow = self
                        .tabs
                        .iter()
                        .find(|tab| tab.id == Some(id))
                        .is_some_and(|tab| tab.workflow_running);
                    if let Some(tab) = self.tab(id) {
                        tab.transfer.progress(progress);
                    }
                    let pct = progress
                        .sent
                        .saturating_mul(100)
                        .checked_div(progress.total)
                        .unwrap_or(0)
                        .min(100);
                    self.notice = if workflow {
                        format!(
                            "工作流：Xmodem 传输 {pct}%（{} / {} 字节）",
                            progress.sent, progress.total
                        )
                    } else {
                        format!(
                            "Xmodem 传输 {pct}%（{} / {} 字节）",
                            progress.sent, progress.total
                        )
                    };
                }
                SessionEvent::TransferStep { id, msg, ts } => {
                    let workflow = self
                        .tabs
                        .iter()
                        .find(|tab| tab.id == Some(id))
                        .is_some_and(|tab| tab.workflow_running);
                    if let Some(tab) = self.tab(id) {
                        tab.transfer.step(msg.clone(), ts);
                    }
                    // Keep handshake/status text visible before the first Progress event.
                    if workflow {
                        self.notice = format!("工作流：Xmodem · {msg}");
                    }
                }
                SessionEvent::TransferDone { id } => {
                    let workflow = self
                        .tabs
                        .iter()
                        .find(|tab| tab.id == Some(id))
                        .is_some_and(|tab| tab.workflow_running);
                    if let Some(tab) = self.tab(id) {
                        tab.transfer.finish("传输完成".into());
                    }
                    if !workflow {
                        self.notice = "传输完成".into();
                    }
                }
                SessionEvent::TransferFailed { id, msg } => {
                    let workflow = self
                        .tabs
                        .iter()
                        .find(|tab| tab.id == Some(id))
                        .is_some_and(|tab| tab.workflow_running);
                    if let Some(tab) = self.tab(id) {
                        tab.transfer.finish(msg.clone());
                    }
                    if !workflow {
                        self.notice = format!("传输未完成：{msg}");
                    }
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
                        tab.workflow_running = false;
                    }
                }
                SessionEvent::Reconnecting { msg, .. } => self.notice = msg,
                SessionEvent::Reconnected { .. } => self.notice = "已重连".into(),
                SessionEvent::ScriptRunning { id, running } => {
                    if let Some(tab) = self.tab(id) {
                        tab.script.running = running;
                    }
                }
                SessionEvent::WorkflowRunning { id, running } => {
                    if let Some(tab) = self.tab(id) {
                        tab.workflow_running = running;
                    }
                }
                SessionEvent::WorkflowStep { msg, .. } => {
                    self.notice = format!("工作流：{msg}");
                }
                SessionEvent::WorkflowDone { .. } => {
                    self.notice = "工作流完成".into();
                }
                SessionEvent::WorkflowFailed { msg, .. } => {
                    self.notice = format!("工作流失败：{msg}");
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
        match button.mode {
            QuickMode::Workflow => self.quick_workflow(id, button),
            QuickMode::Once => self.quick_once(id, button),
        }
    }
    fn quick_once(&mut self, id: SessionId, button: QuickButton) {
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
    fn quick_workflow(&mut self, id: SessionId, button: QuickButton) {
        if self
            .tabs
            .iter()
            .find(|tab| tab.id == Some(id))
            .is_some_and(|tab| tab.workflow_running)
        {
            report(
                self.manager.route(id, Command::StopWorkflow),
                &mut self.notice,
            );
            if self.notice.is_empty() {
                self.notice = format!("已停止工作流「{}」", button.label);
            }
            return;
        }
        if self.manager.state(id) != Some(SessionState::Open) {
            self.notice = "目标串口未就绪".into();
            return;
        }
        let steps = match workflow::parse(&button.workflow) {
            Ok(steps) if !steps.is_empty() => steps,
            Ok(_) => {
                self.notice = "工作流不能为空".into();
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
        report(
            self.manager
                .route(id, Command::RunWorkflow { steps, firmware }),
            &mut self.notice,
        );
        if self.notice.is_empty() {
            self.notice = format!("已启动工作流「{}」", button.label);
        }
    }
}

fn notice_color(notice: &str, p: Palette) -> egui::Color32 {
    if notice.is_empty() {
        p.text_secondary
    } else if notice.contains("失败")
        || notice.contains("错误")
        || notice.contains("无效")
        || notice.contains("未打开")
        || notice.contains("未就绪")
        || notice.contains("未完成")
        || notice.contains("不能为空")
    {
        p.red
    } else if notice.contains("完成")
        || notice.contains("已重连")
        || notice.contains("已复制")
        || notice.contains("已匹配")
    {
        p.green
    } else {
        p.amber
    }
}

impl eframe::App for SerialKit {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.events();
        let p = self.theme.palette();
        let mut changed = false;

        egui::TopBottomPanel::top("tabs")
            .frame(
                egui::Frame::NONE
                    .fill(p.chrome_bg)
                    .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                    .inner_margin(egui::Margin::symmetric(12, 7)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (i, tab) in self.tabs.iter().enumerate() {
                        let name = &tab.cfg.port.port_name;
                        let base = if name.is_empty() {
                            format!("会话 {}", i + 1)
                        } else {
                            name.clone()
                        };
                        let active = self.active == i;
                        let mut job = egui::text::LayoutJob::default();
                        let font = egui::TextStyle::Button.resolve(ui.style());
                        let text_color = if active {
                            p.text_primary
                        } else {
                            p.text_secondary
                        };
                        job.append(
                            &base,
                            0.0,
                            egui::TextFormat::simple(font.clone(), text_color),
                        );
                        let badge = match tab.id.and_then(|id| self.manager.state(id)) {
                            Some(SessionState::Transferring) => Some((" ↑", p.accent)),
                            Some(SessionState::Open) => Some((" ●", p.green)),
                            Some(SessionState::Reconnecting) => Some((" ⟳", p.amber)),
                            Some(_) => Some((" …", p.text_secondary)),
                            None => None,
                        };
                        if let Some((sym, color)) = badge {
                            job.append(sym, 0.0, egui::TextFormat::simple(font, color));
                        }
                        let btn = egui::Button::new(job)
                            .fill(if active {
                                p.segment_active
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .stroke(if active {
                                egui::Stroke::new(1.0_f32, p.hairline)
                            } else {
                                egui::Stroke::NONE
                            })
                            .corner_radius(egui::CornerRadius::same(7));
                        if ui.add(btn).clicked() {
                            self.active = i;
                        }
                    }
                    ui.separator();
                    if ui.button("＋").on_hover_text("新建会话").clicked() {
                        self.active = self.tabs.len();
                        self.tabs.push(SessionTab::new(SessionConfig::default()));
                        changed = true;
                    }
                    if ui
                        .add_enabled(
                            self.tabs[self.active].id.is_none() && self.tabs.len() > 1,
                            egui::Button::new("移除"),
                        )
                        .on_hover_text("移除当前已关闭的会话标签")
                        .clicked()
                    {
                        self.tabs.remove(self.active);
                        self.active = self.active.min(self.tabs.len() - 1);
                        changed = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let toggle_label = if self.show_quickbar {
                            "快捷栏 ▸"
                        } else {
                            "◂ 快捷栏"
                        };
                        if ui
                            .selectable_label(self.show_quickbar, toggle_label)
                            .on_hover_text("显示或隐藏右侧快捷发送栏")
                            .clicked()
                        {
                            self.show_quickbar = !self.show_quickbar;
                        }
                        let theme_label = match self.theme {
                            ThemeMode::Dark => "浅色",
                            ThemeMode::Light => "深色",
                        };
                        if ui
                            .button(theme_label)
                            .on_hover_text("切换浅色 / 深色外观")
                            .clicked()
                        {
                            self.theme = self.theme.toggle();
                            theme::apply(ctx, self.theme);
                        }
                    });
                });
            });

        if self.show_quickbar {
            egui::SidePanel::right("quickbar")
                .resizable(true)
                .default_width(196.0)
                .min_width(145.0)
                .max_width(360.0)
                .frame(
                    egui::Frame::NONE
                        .fill(p.sidebar_bg)
                        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                        .inner_margin(egui::Margin::symmetric(12, 10)),
                )
                .show(ctx, |ui| {
                    match self.quick_bar.show(ui, &mut self.quick_buttons, p) {
                        Some(Action::Send(button)) => self.quick_send(button),
                        Some(Action::Changed) => changed = true,
                        None => {}
                    }
                });
        }

        egui::TopBottomPanel::bottom("notice")
            .frame(
                egui::Frame::NONE
                    .fill(p.chrome_bg)
                    .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                    .inner_margin(egui::Margin::symmetric(12, 5)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let dot_color = notice_color(&self.notice, p);
                    ui.label(egui::RichText::new("●").small().color(dot_color));
                    if self.notice.is_empty() {
                        ui.label(egui::RichText::new("就绪").small().color(p.text_secondary));
                    } else {
                        ui.label(
                            egui::RichText::new(&self.notice)
                                .small()
                                .color(p.text_primary),
                        );
                        if ui.small_button("✖").on_hover_text("清除提示").clicked() {
                            self.notice.clear();
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let summary = self.tabs[self.active].status_summary(&self.manager);
                        ui.label(
                            egui::RichText::new(summary)
                                .small()
                                .monospace()
                                .color(p.text_secondary),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(p.window_bg)
                    .inner_margin(egui::Margin::symmetric(12, 10)),
            )
            .show(ctx, |ui| {
                ui.push_id(self.active, |ui| {
                    changed |= self.tabs[self.active].show(
                        ui,
                        &mut self.manager,
                        &mut self.ports,
                        &mut self.notice,
                        p,
                    );
                });
            });

        if changed {
            self.save_config();
        }
    }
}
