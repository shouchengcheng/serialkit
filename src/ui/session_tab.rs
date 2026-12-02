use eframe::egui;
use serialkit::{
    config::{
        DataBits, FlowControl, LogConfig, Parity, PayloadFormat, QuickButton, SessionConfig,
        StopBits,
    },
    session::{Command, SessionId, SessionManager, SessionState},
    view::{DisplayMode, RxBuffer},
};
use std::time::Duration;

pub struct SessionTab {
    pub cfg: SessionConfig,
    pub id: Option<SessionId>,
    pub rx: RxBuffer,
    pub transfer: super::transfer::TransferDialog,
    pub(super) script: super::script::ScriptDialog,
    log: LogConfig,
    pub logging: bool,
    mode: DisplayMode,
    autoscroll: bool,
    timestamps: bool,
    pub periodic: bool,
    interval_ms: u32,
    send: QuickButton,
    search: String,
    search_regex: bool,
    show_settings: bool,
    /// 选择期间冻结显示：(冻结时的总行数, 可见行范围, 已合并文本)
    frozen: Option<(usize, std::ops::Range<usize>, egui::text::LayoutJob)>,
}

impl SessionTab {
    pub fn new(cfg: SessionConfig) -> Self {
        Self {
            log: cfg.log.clone().unwrap_or_default(),
            cfg,
            id: None,
            rx: RxBuffer::default(),
            transfer: Default::default(),
            script: Default::default(),
            logging: false,
            mode: DisplayMode::Text,
            autoscroll: true,
            timestamps: false,
            periodic: false,
            interval_ms: 1000,
            send: QuickButton::default(),
            search: String::new(),
            search_regex: false,
            show_settings: true,
            frozen: None,
        }
    }

    pub fn status_summary(&self, mgr: &SessionManager) -> String {
        let port = if self.cfg.port.port_name.is_empty() {
            "未选择串口"
        } else {
            &self.cfg.port.port_name
        };
        let data = match self.cfg.port.data_bits {
            DataBits::Five => '5',
            DataBits::Six => '6',
            DataBits::Seven => '7',
            DataBits::Eight => '8',
        };
        let parity = match self.cfg.port.parity {
            Parity::None => 'N',
            Parity::Odd => 'O',
            Parity::Even => 'E',
        };
        let stop = match self.cfg.port.stop_bits {
            StopBits::One => '1',
            StopBits::Two => '2',
        };
        let state = match self.id.and_then(|id| mgr.state(id)) {
            Some(SessionState::Opening) => "正在打开",
            Some(SessionState::Open) => "已连接",
            Some(SessionState::Transferring) => "传输中",
            Some(SessionState::Reconnecting) => "重连中",
            Some(SessionState::Closing) => "正在关闭",
            None => "未连接",
        };
        format!(
            "{port} · {} {data}{parity}{stop} · {state} · 缓冲 {} 行",
            self.cfg.port.baud,
            self.rx.rows(self.mode)
        )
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

        let filter = egui::TopBottomPanel::top("session_controls")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                bottom: 4,
                ..Default::default()
            }))
            .show_inside(ui, |ui| {
                // 第一行：高频连接操作栏（打开/关闭主按钮前置，避免换行被挤出视线）
                ui.horizontal_wrapped(|ui| {
                    match state {
                        None => {
                            let open_btn = egui::Button::new(
                                egui::RichText::new("打开串口").color(egui::Color32::WHITE),
                            )
                            .fill(egui::Color32::from_rgb(35, 134, 54));
                            if ui.add(open_btn).clicked() {
                                match mgr
                                    .open_serial(self.cfg.port.clone(), self.cfg.auto_reconnect)
                                {
                                    Ok(id) => {
                                        self.id = Some(id);
                                        if self.cfg.log.is_some() {
                                            report(
                                                mgr.route(
                                                    id,
                                                    Command::SetLog(self.cfg.log.clone()),
                                                ),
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
                            let close_btn = egui::Button::new(
                                egui::RichText::new("关闭串口").color(egui::Color32::WHITE),
                            )
                            .fill(egui::Color32::from_rgb(190, 58, 58));
                            if ui.add(close_btn).clicked() {
                                report(mgr.close(self.id.unwrap()), notice);
                            }
                            if state == Some(SessionState::Reconnecting) {
                                ui.colored_label(egui::Color32::from_rgb(230, 165, 30), "⟳ 重连中");
                            }
                        }
                    }
                    ui.add_enabled_ui(state.is_none(), |ui| {
                        let cfg = &mut self.cfg.port;
                        egui::ComboBox::from_id_salt("ports")
                            .width(105.0)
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
                                .desired_width(90.0),
                        );
                        if ui.button("刷新").clicked() {
                            super::app::refresh_ports(ports, notice);
                        }
                        ui.add(
                            egui::DragValue::new(&mut cfg.baud)
                                .range(1..=u32::MAX)
                                .speed(100.0)
                                .prefix("波特率 "),
                        );
                    });
                    ui.separator();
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
                    let settings_label = if self.show_settings {
                        "▾ 参数与日志"
                    } else {
                        "▸ 参数与日志"
                    };
                    if ui
                        .selectable_label(self.show_settings, settings_label)
                        .clicked()
                    {
                        self.show_settings = !self.show_settings;
                    }
                    if self.logging {
                        ui.colored_label(egui::Color32::from_rgb(35, 185, 110), "● 日志写入中");
                    }
                });

                // 可折叠区域：串口高级参数 + 日志配置
                if self.show_settings {
                    ui.add_space(2.0);
                    egui::Frame::group(ui.style())
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.add_enabled_ui(state.is_none(), |ui| {
                                    let cfg = &mut self.cfg.port;
                                    super::choices(ui, "数据位", &mut cfg.data_bits, DataBits::ALL);
                                    super::choices(ui, "停止位", &mut cfg.stop_bits, StopBits::ALL);
                                    super::choices(ui, "校验", &mut cfg.parity, Parity::ALL);
                                    super::choices(
                                        ui,
                                        "流控",
                                        &mut cfg.flow_control,
                                        FlowControl::ALL,
                                    );
                                    ui.checkbox(&mut self.cfg.auto_reconnect, "自动重连");
                                });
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
                                    let mut path_text = self.log.path.display().to_string();
                                    let path_width =
                                        (ui.available_width() - 260.0).clamp(160.0, 420.0);
                                    let path_edit = ui.add(
                                        egui::TextEdit::singleline(&mut path_text)
                                            .hint_text("日志文件路径，目录不存在会自动创建")
                                            .desired_width(path_width),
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
                                    ui.checkbox(&mut self.log.log_tx, "记录 TX");
                                    let mut mb = self.log.max_size_mb.unwrap_or(0);
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut mb)
                                                .range(0..=u32::MAX)
                                                .prefix("滚动 MB "),
                                        )
                                        .on_hover_text("0 表示不滚动；最多保留 5 份归档")
                                        .changed()
                                    {
                                        self.log.max_size_mb = (mb > 0).then_some(mb);
                                    }
                                    if toggled
                                        || (enabled
                                            && !editing_path
                                            && self.cfg.log.as_ref() != Some(&self.log))
                                    {
                                        self.cfg.log = enabled.then(|| self.log.clone());
                                        if let Some(id) = self.id {
                                            report(
                                                mgr.route(
                                                    id,
                                                    Command::SetLog(self.cfg.log.clone()),
                                                ),
                                                notice,
                                            );
                                        }
                                    }
                                });
                            });
                        });
                }

                // 第二行：合并显示选项与搜索栏（宽屏单行，窄屏自动换行不裁切）
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.mode, DisplayMode::Text, "文本");
                    ui.selectable_value(&mut self.mode, DisplayMode::Hex, "HEX");
                    if ui.button("清屏").clicked() {
                        self.rx.clear();
                        self.frozen = None;
                    }
                    ui.checkbox(&mut self.autoscroll, "自动滚动");
                    ui.checkbox(&mut self.timestamps, "时间戳");
                    if transferring {
                        ui.colored_label(
                            egui::Color32::from_rgb(96, 156, 255),
                            "传输中 · 终端暂停",
                        );
                    }
                    ui.separator();
                    ui.label("搜索");
                    egui::ComboBox::from_id_salt("search_mode")
                        .width(56.0)
                        .selected_text(if self.search_regex {
                            "正则"
                        } else {
                            "匹配"
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.search_regex, false, "匹配");
                            ui.selectable_value(&mut self.search_regex, true, "正则");
                        });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text("关键字或正则，仅显示匹配行")
                            .desired_width(200.0),
                    );
                    if !self.search.is_empty() && ui.small_button("✖").clicked() {
                        self.search.clear();
                    }
                    if self.search.is_empty() {
                        return None;
                    }
                    let matcher: Box<dyn Fn(&str) -> bool> = if self.search_regex {
                        match regex::Regex::new(&self.search) {
                            Ok(re) => Box::new(move |s| re.is_match(s)),
                            Err(_) => {
                                ui.colored_label(egui::Color32::RED, "正则无效");
                                return None;
                            }
                        }
                    } else {
                        let needle = self.search.clone();
                        Box::new(move |s| s.contains(needle.as_str()))
                    };
                    let hits: Vec<usize> = (0..self.rx.rows(self.mode))
                        .filter(|&i| matcher(&self.rx.row(self.mode, i)))
                        .collect();
                    ui.label(egui::RichText::new(format!("{} 行匹配", hits.len())).weak());
                    Some(hits)
                })
                .inner
            })
            .inner;

        // 底部发送面板：先于中间接收区分配空间，彻底消除硬编码高度导致的裁切或留白
        egui::TopBottomPanel::bottom("send_bar")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                top: 4,
                ..Default::default()
            }))
            .show_inside(ui, |ui| {
                let previous = self.send.clone();
                let can_send = state == Some(SessionState::Open);
                // 发送输入主行：输入框自适应填满剩余宽度
                ui.horizontal(|ui| {
                    let input_width = (ui.available_width() - 68.0).max(120.0);
                    let input = ui.add(
                        egui::TextEdit::singleline(&mut self.send.payload)
                            .hint_text("输入发送内容（文本支持 \\r \\n \\t \\xHH 转义，回车发送）")
                            .desired_width(input_width),
                    );
                    let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui
                        .add_enabled(
                            can_send,
                            egui::Button::new("发送").min_size(egui::vec2(58.0, 0.0)),
                        )
                        .clicked()
                        || (can_send && enter))
                        && !self.send.payload.is_empty()
                    {
                        match self.send.bytes() {
                            Ok(data) => {
                                report(mgr.route(self.id.unwrap(), Command::Send(data)), notice)
                            }
                            Err(e) => *notice = e.to_string(),
                        }
                        if enter {
                            input.request_focus();
                        }
                    }
                });
                // 发送选项行
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    super::choices(ui, "发送格式", &mut self.send.format, PayloadFormat::ALL);
                    ui.checkbox(&mut self.send.append_crlf, "追加 CRLF");
                    ui.separator();
                    let toggled = ui
                        .add_enabled(
                            can_send || self.periodic,
                            egui::Checkbox::new(&mut self.periodic, "定时发送"),
                        )
                        .changed();
                    let interval_changed = ui
                        .add(
                            egui::DragValue::new(&mut self.interval_ms)
                                .range(10..=u32::MAX)
                                .suffix(" ms"),
                        )
                        .changed();
                    if let Some(id) = self.id.filter(|_| {
                        toggled || (self.periodic && (interval_changed || self.send != previous))
                    }) {
                        let schedule = if self.periodic {
                            match self.send.bytes() {
                                Ok(data) if !data.is_empty() => {
                                    Some((data, Duration::from_millis(self.interval_ms.into())))
                                }
                                Ok(_) => {
                                    *notice = "定时发送内容不能为空".into();
                                    self.periodic = false;
                                    None
                                }
                                Err(e) => {
                                    *notice = e;
                                    self.periodic = false;
                                    None
                                }
                            }
                        } else {
                            None
                        };
                        report(mgr.route(id, Command::SetPeriodic(schedule)), notice);
                    }
                    ui.separator();
                    let script_label = if self.script.running {
                        "脚本发送… (运行中)"
                    } else {
                        "脚本发送…"
                    };
                    if ui.button(script_label).clicked() {
                        self.script.open = true;
                    }
                });
            });

        // 中间接收区：自动占满剩余全部高度
        let total = filter.as_ref().map_or(self.rx.rows(self.mode), Vec::len);
        let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| {
                egui::Frame::group(ui.style())
                    .fill(ui.visuals().extreme_bg_color)
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        // 选中后右键自动复制：在行渲染前注入 Copy 事件，egui 的标签选区会把选中文本写入剪贴板。
                        // 左键按下开始选择时冻结显示，避免新数据滚动导致选区错位；右键复制后解冻。
                        let rx_rect = ui.available_rect_before_wrap();
                        let hovered = ui.rect_contains_pointer(rx_rect);
                        if hovered && ui.input(|i| i.pointer.primary_pressed()) {
                            self.frozen = Some((total, 0..0, Default::default()));
                        }
                        let mut unfreeze = false;
                        if hovered && ui.input(|i| i.pointer.secondary_clicked()) {
                            ui.ctx().input_mut(|i| i.events.push(egui::Event::Copy));
                            *notice = "已复制选中内容".into();
                            unfreeze = true;
                        }
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            unfreeze = true;
                        }
                        let total = self.frozen.as_ref().map_or(total, |f| f.0);
                        if total == 0 {
                            ui.label(
                                egui::RichText::new(if filter.is_some() {
                                    "无匹配行"
                                } else {
                                    "等待接收数据…"
                                })
                                .monospace()
                                .weak(),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("rx")
                                .auto_shrink([false, false])
                                .stick_to_bottom(self.autoscroll && self.frozen.is_none())
                                .show_rows(ui, row_height, total, |ui, rows| {
                                    ui.with_layout(
                                        egui::Layout::top_down(egui::Align::LEFT),
                                        |ui| {
                                            // 可见行合并为一个多行 Label：选区落在同一 galley 内，跨行选择/复制完整。
                                            if let Some((_, r, job)) = &self.frozen {
                                                if *r == rows && !job.text.is_empty() {
                                                    ui.add(
                                                        egui::Label::new(job.clone())
                                                            .wrap()
                                                            .selectable(true),
                                                    );
                                                    return;
                                                }
                                            }
                                            let mut merged = egui::text::LayoutJob::default();
                                            for (n, index) in rows.clone().enumerate() {
                                                let index =
                                                    filter.as_ref().map_or(index, |h| h[index]);
                                                let job = self.receive_row(ui, index);
                                                if n > 0 {
                                                    let fmt = job
                                                        .sections
                                                        .first()
                                                        .map(|s| s.format.clone())
                                                        .unwrap_or_default();
                                                    merged.append("\n", 0.0, fmt);
                                                }
                                                for s in &job.sections {
                                                    merged.append(
                                                        &job.text[s.byte_range.clone()],
                                                        s.leading_space,
                                                        s.format.clone(),
                                                    );
                                                }
                                            }
                                            if let Some(f) = &mut self.frozen {
                                                f.1 = rows;
                                                f.2 = merged.clone();
                                            }
                                            ui.add(
                                                egui::Label::new(merged).wrap().selectable(true),
                                            );
                                        },
                                    );
                                });
                        }
                        if unfreeze {
                            self.frozen = None;
                            ui.ctx().request_repaint();
                        } else if self.frozen.is_some() {
                            ui.label(
                                egui::RichText::new("选择中，显示已暂停（右键复制或 Esc 恢复）")
                                    .small()
                                    .weak(),
                            );
                        }
                    });
            });

        self.script
            .show(ui, &mut self.cfg.script, self.id, mgr, notice);
        self.transfer.show(ui.ctx(), self.id, state, mgr, notice);
        self.cfg != before
    }

    fn receive_row(&self, ui: &egui::Ui, index: usize) -> egui::text::LayoutJob {
        use egui::Color32;
        const COLORS: [(u8, u8, u8); 16] = [
            (0, 0, 0),
            (205, 49, 49),
            (13, 146, 82),
            (160, 127, 0),
            (59, 120, 224),
            (173, 69, 189),
            (17, 135, 160),
            (180, 180, 180),
            (112, 112, 112),
            (249, 80, 80),
            (35, 209, 139),
            (245, 210, 64),
            (96, 156, 255),
            (223, 108, 221),
            (41, 184, 219),
            (255, 255, 255),
        ];
        let mut job = egui::text::LayoutJob::default();
        let format = egui::TextFormat::simple(
            egui::TextStyle::Monospace.resolve(ui.style()),
            ui.visuals().text_color(),
        );
        if self.timestamps {
            if let Some(ts) = self.rx.row_timestamp(self.mode, index) {
                job.append(
                    &format!("[{}] ", ts.format("%H:%M:%S%.3f")),
                    0.0,
                    format.clone(),
                );
            }
        }
        match self.mode {
            DisplayMode::Hex => job.append(&self.rx.row(self.mode, index), 0.0, format),
            DisplayMode::Text => {
                for (color, text) in self.rx.text_spans(index) {
                    let mut format = format.clone();
                    if let Some(code) = color {
                        let (r, g, b) = COLORS[usize::from(code)];
                        format.color = Color32::from_rgb(r, g, b);
                    }
                    job.append(&text, 0.0, format);
                }
            }
        }
        job
    }
}

pub fn report(result: std::io::Result<()>, notice: &mut String) {
    if let Err(e) = result {
        *notice = e.to_string();
    }
}
