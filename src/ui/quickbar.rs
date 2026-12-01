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
        ui.horizontal(|ui| {
            ui.strong("快捷发送");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("＋ 新增").clicked() {
                    self.editor = Some((None, QuickButton::default()));
                }
            });
        });
        ui.label(egui::RichText::new("左键发送 · 右键编辑").small().weak());
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("quickbar")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if buttons.is_empty() {
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new("暂无快捷按钮\n点击上方「＋ 新增」添加")
                            .small()
                            .weak(),
                    );
                }
                for (index, button) in buttons.iter().enumerate() {
                    let tip = match &button.target {
                        Some(target) => format!("[{target}] {}", button.payload),
                        None => button.payload.clone(),
                    };
                    let response = ui
                        .add_sized(
                            [ui.available_width(), 26.0],
                            egui::Button::new(&button.label),
                        )
                        .on_hover_text(tip);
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
            });
        if let Some((index, draft)) = &mut self.editor {
            let mut open = true;
            let mut finish = false;
            egui::Window::new("编辑快捷按钮")
                .collapsible(false)
                .default_width(360.0)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.label("按钮名称");
                    ui.add(
                        egui::TextEdit::singleline(&mut draft.label)
                            .hint_text("例如：查询版本")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        super::choices(ui, "负载格式", &mut draft.format, PayloadFormat::ALL);
                        ui.checkbox(&mut draft.append_crlf, "追加 CRLF");
                    });
                    ui.add_space(4.0);
                    ui.label("发送内容");
                    ui.add(
                        egui::TextEdit::multiline(&mut draft.payload)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .hint_text(r"发送内容；文本格式支持 \r \n \t \0 \\ \xHH"),
                    );
                    if let Err(e) = draft.bytes() {
                        ui.colored_label(egui::Color32::RED, e);
                    }
                    ui.add_space(4.0);
                    ui.label("目标串口（留空表示当前活动会话）");
                    let mut target = draft.target.clone().unwrap_or_default();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut target)
                                .hint_text("例如：COM3 或 /dev/ttyUSB0")
                                .desired_width(f32::INFINITY),
                        )
                        .changed()
                    {
                        draft.target = (!target.is_empty()).then_some(target);
                    }
                    let valid = !draft.label.trim().is_empty()
                        && draft.bytes().is_ok_and(|bytes| !bytes.is_empty());
                    ui.add_space(6.0);
                    ui.separator();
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
                        if ui.button("取消").clicked() {
                            finish = true;
                        }
                        if let Some(i) = *index {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .button(
                                            egui::RichText::new("删除")
                                                .color(egui::Color32::from_rgb(210, 70, 70)),
                                        )
                                        .clicked()
                                    {
                                        buttons.remove(i);
                                        finish = true;
                                        action = Some(Action::Changed);
                                    }
                                },
                            );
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
                .default_width(340.0)
                .show(ui.ctx(), |ui| {
                    ui.label("命令将在块间插入，可能干扰传输。设备回复不会显示在终端。");
                    ui.add_space(6.0);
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
