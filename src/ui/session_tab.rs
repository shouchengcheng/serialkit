use eframe::egui;
use serialkit::{
    config::{
        DataBits, FlowControl, LogConfig, Parity, PayloadFormat, QuickButton, SessionConfig,
        StopBits,
    },
    session::{Command, SessionId, SessionManager, SessionState},
    view::{DisplayMode, RxBuffer},
};

pub struct SessionTab {
    pub cfg: SessionConfig,
    pub id: Option<SessionId>,
    pub rx: RxBuffer,
    pub transfer: super::transfer::TransferDialog,
    log: LogConfig,
    pub logging: bool,
    mode: DisplayMode,
    autoscroll: bool,
    send: QuickButton,
}

impl SessionTab {
    pub fn new(cfg: SessionConfig) -> Self {
        Self {
            log: cfg.log.clone().unwrap_or_default(),
            cfg,
            id: None,
            rx: RxBuffer::default(),
            transfer: Default::default(),
            logging: false,
            mode: DisplayMode::Text,
            autoscroll: true,
            send: QuickButton::default(),
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        mgr: &mut SessionManager,
        ports: &mut Vec<String>,
        notice: &mut String,
    ) -> bool {
        let before = self.cfg.clone();
        let state = self.id.and_then(|id| mgr.state(id));
        let transferring = state == Some(SessionState::Transferring);
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(state.is_none(), |ui| {
                let cfg = &mut self.cfg.port;
                egui::ComboBox::from_id_salt("ports")
                    .selected_text(if cfg.port_name.is_empty() {
                        "选择串口"
                    } else {
                        &cfg.port_name
                    })
                    .show_ui(ui, |ui| {
                        for port in ports.iter() {
                            ui.selectable_value(&mut cfg.port_name, port.clone(), port);
                        }
                    });
                ui.add(
                    egui::TextEdit::singleline(&mut cfg.port_name)
                        .hint_text("串口名称")
                        .desired_width(95.0),
                );
                if ui.button("刷新").clicked() {
                    super::app::refresh_ports(ports, notice);
                }
                ui.add(
                    egui::DragValue::new(&mut cfg.baud)
                        .range(1..=u32::MAX)
                        .prefix("波特率 "),
                );
                super::choices(ui, "数据位", &mut cfg.data_bits, DataBits::ALL);
                super::choices(ui, "停止位", &mut cfg.stop_bits, StopBits::ALL);
                super::choices(ui, "校验", &mut cfg.parity, Parity::ALL);
                super::choices(ui, "流控", &mut cfg.flow_control, FlowControl::ALL);
            });
            match state {
                None => {
                    if ui.button("打开").clicked() {
                        match mgr.open(self.cfg.port.clone()) {
                            Ok(id) => {
                                self.id = Some(id);
                                if self.cfg.log.is_some() {
                                    report(
                                        mgr.route(id, Command::SetLog(self.cfg.log.clone())),
                                        notice,
                                    );
                                }
                            }
                            Err(e) => *notice = e.to_string(),
                        }
                    }
                }
                Some(SessionState::Closing) => {
                    ui.label("正在关闭…");
                }
                _ => {
                    if ui.button("关闭串口").clicked() {
                        report(mgr.close(self.id.unwrap()), notice);
                    }
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!transferring, |ui| {
                if ui.button("选择日志文件…").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("serialkit.log")
                        .save_file()
                    {
                        self.log.path = path;
                    }
                }
                ui.checkbox(&mut self.log.log_tx, "记录 TX");
                let mut path_text = self.log.path.display().to_string();
                let path_edit = ui.add(
                    egui::TextEdit::singleline(&mut path_text)
                        .hint_text("日志文件路径，目录不存在会自动创建")
                        .desired_width(320.0),
                );
                if path_edit.changed() {
                    self.log.path = path_text.trim().into();
                }
                let editing_path = path_edit.has_focus();
                let mut enabled = self.cfg.log.is_some();
                let toggled = ui
                    .add_enabled(
                        enabled || !self.log.path.as_os_str().is_empty(),
                        egui::Checkbox::new(&mut enabled, "启用日志"),
                    )
                    .changed();
                if toggled || (enabled && !editing_path && self.cfg.log.as_ref() != Some(&self.log))
                {
                    self.cfg.log = enabled.then(|| self.log.clone());
                    if let Some(id) = self.id {
                        report(mgr.route(id, Command::SetLog(self.cfg.log.clone())), notice);
                    }
                }
                if self.logging {
                    ui.label("日志写入中");
                }
            });
            if ui
                .add_enabled(
                    state == Some(SessionState::Open),
                    egui::Button::new("Xmodem 上传…"),
                )
                .clicked()
            {
                self.transfer.open();
            }
            if transferring && ui.button("查看传输").clicked() {
                self.transfer.open();
            }
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.mode, DisplayMode::Text, "文本");
            ui.selectable_value(&mut self.mode, DisplayMode::Hex, "HEX");
            if ui.button("清屏").clicked() {
                self.rx.clear();
            }
            ui.checkbox(&mut self.autoscroll, "自动滚动");
            if transferring {
                ui.label("传输中 · 终端暂停");
            }
        });
        let height = (ui.available_height() - 62.0).max(60.0);
        let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt("rx")
                .auto_shrink([false, false])
                .min_scrolled_height(height)
                .max_height(height)
                .stick_to_bottom(self.autoscroll)
                .show_rows(ui, row_height, self.rx.rows(self.mode), |ui, rows| {
                    ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        for index in rows {
                            let text = self.rx.row(self.mode, index);
                            ui.add(
                                egui::Label::new(egui::RichText::new(text).monospace()).truncate(),
                            );
                        }
                    });
                });
        });
        ui.horizontal_wrapped(|ui| {
            super::choices(ui, "发送格式", &mut self.send.format, PayloadFormat::ALL);
            ui.checkbox(&mut self.send.append_crlf, "追加 CRLF");
            let input = ui.add(
                egui::TextEdit::singleline(&mut self.send.payload)
                    .hint_text("输入发送内容（文本支持 \\r \\n \\t \\xHH 转义）")
                    .desired_width(250.0),
            );
            let can_send = state == Some(SessionState::Open);
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui
                .add_enabled(can_send, egui::Button::new("发送"))
                .clicked()
                || (can_send && enter))
                && !self.send.payload.is_empty()
            {
                match self.send.bytes() {
                    Ok(data) => report(mgr.route(self.id.unwrap(), Command::Send(data)), notice),
                    Err(e) => *notice = e.to_string(),
                }
                if enter {
                    input.request_focus();
                }
            }
        });
        self.transfer.show(ui.ctx(), self.id, state, mgr, notice);
        self.cfg != before
    }
}

pub fn report(result: std::io::Result<()>, notice: &mut String) {
    if let Err(e) = result {
        *notice = e.to_string();
    }
}
