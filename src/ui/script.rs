use eframe::egui;
use serialkit::session::{script, Command, SessionId, SessionManager, SessionState};

#[derive(Default)]
pub(super) struct ScriptDialog {
    pub open: bool,
    pub running: bool,
}

impl ScriptDialog {
    pub fn show(
        &mut self,
        ui: &egui::Ui,
        text: &mut String,
        id: Option<SessionId>,
        mgr: &mut SessionManager,
        notice: &mut String,
    ) {
        let running = &mut self.running;
        let state = id.and_then(|id| mgr.state(id));
        egui::Window::new("脚本发送")
            .id(ui.make_persistent_id("script"))
            .open(&mut self.open)
            .show(ui.ctx(), |ui| {
                ui.label(r"每行发送一条；支持 \r \n \xHH。delay 500 等待 500 ms，# 开头为注释。");
                ui.add(
                    egui::TextEdit::multiline(text)
                        .desired_rows(8)
                        .code_editor(),
                );
                if *running {
                    ui.label(if state == Some(SessionState::Transferring) {
                        "传输中 · 脚本暂停"
                    } else {
                        "脚本运行中"
                    });
                }
                ui.horizontal(|ui| {
                    if let Some(id) = id {
                        if ui
                            .add_enabled(
                                !*running && state == Some(SessionState::Open),
                                egui::Button::new("运行"),
                            )
                            .clicked()
                        {
                            match script::parse(text) {
                                Ok(steps) if steps.is_empty() => {
                                    *notice = "脚本没有可执行步骤".into()
                                }
                                Ok(steps) => match mgr.route(id, Command::RunScript(steps)) {
                                    Ok(()) => *running = true,
                                    Err(e) => *notice = e.to_string(),
                                },
                                Err(e) => *notice = e,
                            }
                        }
                        if ui
                            .add_enabled(*running, egui::Button::new("停止"))
                            .clicked()
                        {
                            super::session_tab::report(mgr.route(id, Command::StopScript), notice);
                        }
                    }
                });
            });
    }
}
