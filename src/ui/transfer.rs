use eframe::egui;
use serialkit::{
    protocol::Progress,
    session::{Command, SessionId, SessionManager, SessionState},
};
use std::path::PathBuf;

#[derive(Default)]
pub struct TransferDialog {
    open: bool,
    path: Option<PathBuf>,
    progress: Option<Progress>,
    status: String,
}
impl TransferDialog {
    pub fn open(&mut self) {
        self.open = true;
    }
    pub fn progress(&mut self, progress: Progress) {
        self.progress = Some(progress);
    }
    pub fn finish(&mut self, status: String) {
        self.status = status;
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        id: Option<SessionId>,
        state: Option<SessionState>,
        mgr: &mut SessionManager,
        notice: &mut String,
    ) {
        let running = state == Some(SessionState::Transferring);
        egui::Window::new("Xmodem-1K 固件上传")
            .id(egui::Id::new(("xmodem", id)))
            .collapsible(false)
            .default_width(420.0)
            .open(&mut self.open)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(
                        "请先让设备进入 Xmodem 接收模式。点击开始将向当前串口写入固件。",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!running, egui::Button::new("选择固件…"))
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new().pick_file() {
                            self.path = Some(path);
                            self.progress = None;
                            self.status.clear();
                        }
                    }
                    if let Some(path) = &self.path {
                        ui.label(path.display().to_string());
                    } else {
                        ui.label(egui::RichText::new("未选择文件").weak());
                    }
                });
                if let Some(p) = self.progress {
                    ui.add_space(6.0);
                    let fraction = if p.total == 0 {
                        0.0
                    } else {
                        p.sent as f32 / p.total as f32
                    };
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .text(format!("{} / {} 字节", p.sent, p.total)),
                    );
                }
                if !self.status.is_empty() {
                    ui.add_space(4.0);
                    ui.label(&self.status);
                }
                ui.add_space(6.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if let Some(id) = id {
                        if ui
                            .add_enabled(
                                state == Some(SessionState::Open) && self.path.is_some(),
                                egui::Button::new("开始上传"),
                            )
                            .clicked()
                        {
                            match mgr.route(
                                id,
                                Command::StartTransfer {
                                    path: self.path.clone().unwrap(),
                                },
                            ) {
                                Ok(()) => {
                                    self.progress = None;
                                    self.status = "等待设备握手…".into();
                                }
                                Err(e) => *notice = e.to_string(),
                            }
                        }
                        if ui
                            .add_enabled(running, egui::Button::new("取消传输"))
                            .clicked()
                        {
                            super::session_tab::report(
                                mgr.route(id, Command::CancelTransfer),
                                notice,
                            );
                            self.status = "正在取消…".into();
                        }
                    } else {
                        ui.label(egui::RichText::new("请先打开串口后再上传固件").weak());
                    }
                });
            });
    }
}
