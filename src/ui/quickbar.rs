use eframe::egui;
use serialkit::config::{PayloadFormat, QuickButton};

#[derive(Default)]
pub struct QuickBar {
    editor: Option<(Option<usize>, QuickButton)>,
    warning: Option<(serialkit::session::SessionId, Vec<u8>)>,
}

pub enum Action {
    Send(QuickButton),
    Confirm(serialkit::session::SessionId, Vec<u8>),
    Changed,
}

impl QuickBar {
    pub fn warn(&mut self, id: serialkit::session::SessionId, data: Vec<u8>) {
        self.warning = Some((id, data));
    }
    pub fn show(&mut self, ui: &mut egui::Ui, buttons: &mut Vec<QuickButton>) -> Option<Action> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.label("快捷发送：");
            for (index, button) in buttons.iter().enumerate() {
                let response = ui.button(&button.label);
                if response.clicked() {
                    action = Some(Action::Send(button.clone()));
                }
                response.context_menu(|ui| {
                    if ui.button("编辑").clicked() {
                        self.editor = Some((Some(index), button.clone()));
                        ui.close_menu();
                    }
                });
            }
            if ui.button("新增快捷按钮…").clicked() {
                self.editor = Some((None, QuickButton::default()));
            }
        });
        if let Some((index, draft)) = &mut self.editor {
            let mut open = true;
            let mut finish = false;
            egui::Window::new("编辑快捷按钮")
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.label("按钮名称");
                    ui.text_edit_singleline(&mut draft.label);
                    super::choices(ui, "负载格式", &mut draft.format, PayloadFormat::ALL);
                    ui.text_edit_multiline(&mut draft.payload);
                    ui.checkbox(&mut draft.append_crlf, "追加 CRLF");
                    let mut target = draft.target.clone().unwrap_or_default();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut target)
                                .hint_text("目标串口（留空 = 当前会话）"),
                        )
                        .changed()
                    {
                        draft.target = (!target.is_empty()).then_some(target);
                    }
                    let valid = !draft.label.trim().is_empty()
                        && draft.bytes().is_ok_and(|bytes| !bytes.is_empty());
                    ui.horizontal(|ui| {
                        if ui.add_enabled(valid, egui::Button::new("保存")).clicked() {
                            if let Some(i) = *index {
                                buttons[i] = draft.clone();
                            } else {
                                buttons.push(draft.clone());
                            }
                            finish = true;
                            action = Some(Action::Changed);
                        }
                        if let Some(i) = *index {
                            if ui.button("删除").clicked() {
                                buttons.remove(i);
                                finish = true;
                                action = Some(Action::Changed);
                            }
                        }
                        if ui.button("取消").clicked() {
                            finish = true;
                        }
                    });
                });
            if finish || !open {
                self.editor = None;
            }
        }
        if self.warning.is_some() {
            let mut decision = None;
            egui::Window::new("传输中发送确认")
                .collapsible(false)
                .show(ui.ctx(), |ui| {
                    ui.label("命令将在块间插入，可能干扰传输。设备回复不会显示在终端。");
                    ui.horizontal(|ui| {
                        if ui.button("仍然发送").clicked() {
                            decision = Some(true);
                        }
                        if ui.button("取消").clicked() {
                            decision = Some(false);
                        }
                    });
                });
            if let Some(confirm) = decision {
                let (id, data) = self.warning.take().unwrap();
                if confirm {
                    action = Some(Action::Confirm(id, data));
                }
            }
        }
        action
    }
}
