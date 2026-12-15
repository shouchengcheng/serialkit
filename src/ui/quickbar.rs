use super::theme::{self, Palette};
use eframe::egui;
use serialkit::{
    config::{PayloadFormat, QuickButton, QuickMode},
    session::workflow,
};

#[derive(Default)]
pub struct QuickBar {
    editor: Option<(Option<usize>, QuickButton)>,
}

pub enum Action {
    Send(QuickButton),
    Changed,
}

impl QuickBar {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        buttons: &mut Vec<QuickButton>,
        p: Palette,
    ) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("快捷发送").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("＋ 新增").clicked() {
                    self.editor = Some((None, QuickButton::default()));
                }
            });
        });
        ui.label(
            egui::RichText::new("左键运行 · 右键编辑")
                .small()
                .color(p.text_secondary),
        );
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(2.0);
        egui::ScrollArea::vertical()
            .id_salt("quickbar")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                if buttons.is_empty() {
                    ui.add_space(12.0);
                    ui.label(
                        egui::RichText::new("暂无快捷按钮\n点击上方「＋ 新增」添加")
                            .small()
                            .color(p.text_secondary),
                    );
                }
                for (index, button) in buttons.iter().enumerate() {
                    let tip = match button.mode {
                        QuickMode::Once => match &button.target {
                            Some(target) => format!("[{target}] {}", button.payload),
                            None => button.payload.clone(),
                        },
                        QuickMode::Workflow => {
                            let head = button
                                .workflow
                                .lines()
                                .find(|line| {
                                    let t = line.trim();
                                    !t.is_empty() && !t.starts_with('#')
                                })
                                .unwrap_or("工作流")
                                .trim();
                            match &button.target {
                                Some(target) => format!("[{target}] 工作流 · {head}"),
                                None => format!("工作流 · {head}"),
                            }
                        }
                    };
                    let mut label = egui::text::LayoutJob::default();
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    label.append(
                        &button.label,
                        0.0,
                        egui::TextFormat::simple(font.clone(), p.text_primary),
                    );
                    let small = egui::TextStyle::Small.resolve(ui.style());
                    if button.mode == QuickMode::Workflow {
                        label.append(
                            "  ⌁",
                            0.0,
                            egui::TextFormat::simple(small.clone(), p.accent),
                        );
                    }
                    if let Some(target) = &button.target {
                        label.append(
                            &format!("  {target}"),
                            0.0,
                            egui::TextFormat::simple(small, p.text_secondary),
                        );
                    }
                    let response = ui
                        .add_sized(
                            [ui.available_width(), 30.0],
                            egui::Button::new(label)
                                .fill(p.card_bg)
                                .stroke(egui::Stroke::new(1.0_f32, p.subtle_border))
                                .corner_radius(egui::CornerRadius::same(8)),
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
                .default_width(420.0)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.label(
                        egui::RichText::new("按钮名称")
                            .small()
                            .color(p.text_secondary),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut draft.label)
                            .hint_text("例如：校准升级")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("模式")
                            .small()
                            .color(p.text_secondary),
                    );
                    theme::segmented(
                        ui,
                        p,
                        &mut draft.mode,
                        &[
                            (QuickMode::Once, "单次发送"),
                            (QuickMode::Workflow, "工作流"),
                        ],
                    );
                    ui.add_space(6.0);
                    match draft.mode {
                        QuickMode::Once => {
                            ui.horizontal(|ui| {
                                theme::segmented(
                                    ui,
                                    p,
                                    &mut draft.format,
                                    &[
                                        (PayloadFormat::Text, "文本"),
                                        (PayloadFormat::Hex, "HEX"),
                                    ],
                                );
                                ui.checkbox(&mut draft.append_crlf, "追加 CRLF");
                            });
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new("发送内容")
                                    .small()
                                    .color(p.text_secondary),
                            );
                            ui.add(
                                egui::TextEdit::multiline(&mut draft.payload)
                                    .desired_rows(4)
                                    .desired_width(f32::INFINITY)
                                    .hint_text(r"发送内容；文本格式支持 \r \n \t \0 \\ \xHH"),
                            );
                            if let Err(e) = draft.bytes() {
                                ui.colored_label(p.red, e);
                            }
                        }
                        QuickMode::Workflow => {
                            ui.label(
                                egui::RichText::new(
                                    "工作流 DSL：send / delay / expect / xmodem",
                                )
                                .small()
                                .color(p.text_secondary),
                            );
                            ui.add(
                                egui::TextEdit::multiline(&mut draft.workflow)
                                    .desired_rows(10)
                                    .desired_width(f32::INFINITY)
                                    .code_editor()
                                    .hint_text(
                                        "send \"AT\\r\\n\"\nexpect /OK/ interval=1000\nxmodem block=1024",
                                    ),
                            );
                            match workflow::parse(&draft.workflow) {
                                Ok(steps) if steps.is_empty() => {
                                    ui.colored_label(p.red, "工作流不能为空");
                                }
                                Ok(_) => {}
                                Err(e) => {
                                    ui.colored_label(p.red, e);
                                }
                            }
                        }
                    }
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("目标串口（留空表示当前活动会话）")
                            .small()
                            .color(p.text_secondary),
                    );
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
                        && match draft.mode {
                            QuickMode::Once => draft.bytes().is_ok_and(|bytes| !bytes.is_empty()),
                            QuickMode::Workflow => {
                                workflow::parse(&draft.workflow).is_ok_and(|steps| !steps.is_empty())
                            }
                        };
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(valid, theme::accent_button("保存", p.accent))
                            .clicked()
                        {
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
                                        .button(egui::RichText::new("删除").color(p.red))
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
        action
    }
}
