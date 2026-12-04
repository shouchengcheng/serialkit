use super::theme::{self, Palette};
use chrono::{DateTime, Local};
use eframe::egui;
use serialkit::{
    protocol::{xmodem::BlockSize, Progress},
    session::{Command, SessionId, SessionManager, SessionState},
};
use std::{collections::VecDeque, path::PathBuf};

const MAX_STEPS: usize = 200;

#[derive(Default)]
pub struct TransferDialog {
    open: bool,
    path: Option<PathBuf>,
    block_size: BlockSize,
    progress: Option<Progress>,
    status: String,
    steps: VecDeque<String>,
}
impl TransferDialog {
    pub fn open(&mut self) {
        self.open = true;
    }
    pub fn progress(&mut self, progress: Progress) {
        self.progress = Some(progress);
    }
    pub fn step(&mut self, msg: String, ts: DateTime<Local>) {
        self.status = msg.clone();
        if self.steps.len() >= MAX_STEPS {
            self.steps.pop_front();
        }
        self.steps
            .push_back(format!("[{}] {msg}", ts.format("%H:%M:%S%.3f")));
    }
    pub fn finish(&mut self, status: String) {
        self.status = status.clone();
        if self.steps.len() >= MAX_STEPS {
            self.steps.pop_front();
        }
        self.steps.push_back(format!(
            "[{}] {status}",
            Local::now().format("%H:%M:%S%.3f")
        ));
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        id: Option<SessionId>,
        state: Option<SessionState>,
        mgr: &mut SessionManager,
        notice: &mut String,
        p: Palette,
    ) {
        let running = state == Some(SessionState::Transferring);
        egui::Window::new("Xmodem 固件上传")
            .id(egui::Id::new(("xmodem", id)))
            .collapsible(false)
            .default_width(500.0)
            .open(&mut self.open)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(
                        "请先让设备进入 Xmodem 接收模式。点击开始将等待设备发送 C 后按所选块大小传输。",
                    )
                    .small()
                    .color(p.text_secondary),
                );
                ui.add_space(8.0);
                theme::card_frame(p).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(!running, egui::Button::new("选择固件…"))
                            .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new().pick_file() {
                                self.path = Some(path);
                                self.progress = None;
                                self.status.clear();
                                self.steps.clear();
                            }
                        }
                        if let Some(path) = &self.path {
                            ui.label(egui::RichText::new(path.display().to_string()).monospace());
                        } else {
                            ui.label(egui::RichText::new("未选择固件文件").color(p.text_secondary));
                        }
                    });
                    ui.add_space(6.0);
                    ui.add_enabled_ui(!running, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("块大小").small().color(p.text_secondary));
                            theme::segmented(
                                ui,
                                p,
                                &mut self.block_size,
                                &[(BlockSize::B128, "128 字节"), (BlockSize::B1024, "1024 字节")],
                            );
                        });
                    });
                });
                if let Some(prog) = self.progress {
                    ui.add_space(8.0);
                    let fraction = if prog.total == 0 {
                        0.0
                    } else {
                        prog.sent as f32 / prog.total as f32
                    };
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .fill(p.accent)
                            .text(format!("{} / {} 字节", prog.sent, prog.total)),
                    );
                }
                if !self.status.is_empty() {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(&self.status).strong());
                }
                if !self.steps.is_empty() {
                    ui.add_space(6.0);
                    theme::terminal_frame(p).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .id_salt("xmodem_steps")
                            .max_height(150.0)
                            .auto_shrink([false, false])
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                for line in &self.steps {
                                    ui.label(
                                        egui::RichText::new(line)
                                            .small()
                                            .monospace()
                                            .color(p.text_secondary),
                                    );
                                }
                            });
                    });
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if let Some(id) = id {
                        if ui
                            .add_enabled(
                                state == Some(SessionState::Open) && self.path.is_some(),
                                theme::accent_button("开始上传", p.accent),
                            )
                            .clicked()
                        {
                            match mgr.route(
                                id,
                                Command::StartTransfer {
                                    path: self.path.clone().unwrap(),
                                    block_size: self.block_size,
                                },
                            ) {
                                Ok(()) => {
                                    self.progress = None;
                                    self.steps.clear();
                                    self.status = "准备开始传输…".into();
                                }
                                Err(e) => *notice = e.to_string(),
                            }
                        }
                        if ui
                            .add_enabled(running, theme::accent_button("取消传输", p.red_fill))
                            .clicked()
                        {
                            super::session_tab::report(
                                mgr.route(id, Command::CancelTransfer),
                                notice,
                            );
                            self.status = "正在取消…".into();
                        }
                    } else {
                        ui.label(
                            egui::RichText::new("请先打开串口后再上传固件")
                                .color(p.text_secondary),
                        );
                    }
                });
            });
    }
}
