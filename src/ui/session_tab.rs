use super::theme::{self, Palette};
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
    log_paused: bool,
    mode: DisplayMode,
    autoscroll: bool,
    timestamps: bool,
    pub periodic: bool,
    pub workflow_running: bool,
    interval_ms: u32,
    send: QuickButton,
    search: String,
    search_regex: bool,
    show_settings: bool,
    port_combo_open: bool,
    /// 选择期间冻结：锁住行数并暂停自动滚动；拖选中才锁可见区文本快照。
    frozen: Option<FrozenView>,
    /// 最近一次非空选区文本，避免 egui 在右键按下时重置选区导致复制错误内容
    selected_text: Option<String>,
}

/// 拖选时用 `snapshot` 稳住当前页文本；松开后清空快照，滚动可换页，仍暂停自动滚动。
struct FrozenView {
    total: usize,
    snapshot: Option<(std::ops::Range<usize>, egui::text::LayoutJob)>,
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
            log_paused: false,
            mode: DisplayMode::Text,
            autoscroll: true,
            timestamps: false,
            periodic: false,
            workflow_running: false,
            interval_ms: 1000,
            send: QuickButton::default(),
            search: String::new(),
            search_regex: false,
            show_settings: false,
            port_combo_open: false,
            frozen: None,
            selected_text: None,
        }
    }

    fn framing_code(&self) -> String {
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
        format!("{data}{parity}{stop}")
    }

    pub fn status_summary(&self, mgr: &SessionManager) -> String {
        let port = if self.cfg.port.port_name.is_empty() {
            "未选择串口"
        } else {
            &self.cfg.port.port_name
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
            "{port} · {} {} · {state} · 缓冲 {} 行",
            self.cfg.port.baud,
            self.framing_code(),
            self.rx.rows(self.mode)
        )
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        mgr: &mut SessionManager,
        ports: &mut Vec<String>,
        notice: &mut String,
        p: Palette,
    ) -> bool {
        let before = self.cfg.clone();
        let state = self.id.and_then(|id| mgr.state(id));
        let transferring = state == Some(SessionState::Transferring);

        let filter = egui::TopBottomPanel::top("session_controls")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                bottom: 8,
                ..Default::default()
            }))
            .show_inside(ui, |ui| {
                // 第一行：高频连接操作栏（主路径优先，高级配置折叠到下一层）
                ui.horizontal_wrapped(|ui| {
                    match state {
                        None => {
                            if ui
                                .add(theme::accent_button("打开串口", p.green_fill))
                                .clicked()
                            {
                                self.cfg.log = (!self.log_paused
                                    && !self.log.path.as_os_str().is_empty())
                                .then(|| self.log.clone());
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
                            theme::status_pill(ui, "正在关闭…", p.text_secondary, p.control_bg);
                        }
                        _ => {
                            if ui
                                .add(theme::accent_button("关闭串口", p.red_fill))
                                .clicked()
                            {
                                report(mgr.close(self.id.unwrap()), notice);
                            }
                            if state == Some(SessionState::Reconnecting) {
                                theme::status_pill(ui, "⟳ 重连中", p.amber, p.amber_bg);
                            }
                        }
                    }
                    ui.add_enabled_ui(state.is_none(), |ui| {
                        let was_open = self.port_combo_open;
                        let ir = {
                            let cfg = &mut self.cfg.port;
                            egui::ComboBox::from_id_salt("ports")
                                .width(105.0)
                                .selected_text(if cfg.port_name.is_empty() {
                                    "选择串口"
                                } else {
                                    &cfg.port_name
                                })
                                .show_ui(ui, |ui| {
                                    // 下拉刚展开时先刷新可用串口列表。
                                    if !was_open {
                                        super::app::refresh_ports(ports, notice);
                                    }
                                    for port in ports.clone() {
                                        ui.selectable_value(
                                            &mut cfg.port_name,
                                            port.clone(),
                                            port,
                                        );
                                    }
                                })
                        };
                        self.port_combo_open = ir.inner.is_some();
                        let cfg = &mut self.cfg.port;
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
                    let arrow = if self.show_settings { "▾" } else { "▸" };
                    let settings_label = format!("{arrow} 参数与日志 · {}", self.framing_code());
                    if ui
                        .selectable_label(self.show_settings, settings_label)
                        .on_hover_text("展开或收起数据位、校验、流控、自动重连与日志设置")
                        .clicked()
                    {
                        self.show_settings = !self.show_settings;
                    }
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
                    if self.logging {
                        theme::status_pill(
                            ui,
                            "● 日志写入中",
                            p.green,
                            p.green.gamma_multiply(0.16),
                        );
                    }
                });

                // 可折叠卡片：串口高级参数 + 日志配置
                if self.show_settings {
                    ui.add_space(6.0);
                    theme::card_frame(p).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.add_enabled_ui(state.is_none(), |ui| {
                                let cfg = &mut self.cfg.port;
                                super::choices(ui, "数据位", &mut cfg.data_bits, DataBits::ALL);
                                super::choices(ui, "停止位", &mut cfg.stop_bits, StopBits::ALL);
                                super::choices(ui, "校验", &mut cfg.parity, Parity::ALL);
                                super::choices(ui, "流控", &mut cfg.flow_control, FlowControl::ALL);
                                ui.checkbox(&mut self.cfg.auto_reconnect, "自动重连");
                            });
                        });
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add_enabled_ui(!transferring, |ui| {
                                let mut commit = false;
                                if ui.button("选择日志文件夹…").clicked() {
                                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                                        self.log.path = path;
                                        self.log_paused = false;
                                        commit = true;
                                    }
                                }
                                let mut path_text = self.log.path.display().to_string();
                                let path_width = (ui.available_width() - 125.0).clamp(160.0, 440.0);
                                let path_edit = ui.add(
                                    egui::TextEdit::singleline(&mut path_text)
                                        .hint_text(
                                            "输入或选择日志目录，自动按 串口-YYYYMMDD.log 保存（留空不记录）",
                                        )
                                        .desired_width(path_width),
                                );
                                if path_edit.changed() {
                                    self.log.path = path_text.trim().into();
                                    self.log_paused = false;
                                }
                                let has_path = !self.log.path.as_os_str().is_empty();
                                if has_path
                                    && ui
                                        .small_button("✖")
                                        .on_hover_text("清空路径并停止记录")
                                        .clicked()
                                {
                                    self.log.path.clear();
                                    self.log_paused = false;
                                    commit = true;
                                }
                                let is_enabled = self.cfg.log.is_some();
                                let toggle_btn = if is_enabled {
                                    theme::accent_button("暂停记录", p.amber)
                                } else {
                                    theme::accent_button("开始记录", p.green_fill)
                                };
                                if ui.add_enabled(has_path, toggle_btn).clicked() {
                                    self.log_paused = is_enabled;
                                    commit = true;
                                }
                                let enter = path_edit.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let editing_path = path_edit.has_focus();
                                let desired = (!self.log_paused && has_path)
                                    .then(|| self.log.clone());
                                if (commit || enter || !editing_path) && self.cfg.log != desired {
                                    self.cfg.log = desired;
                                    if let Some(id) = self.id {
                                        report(
                                            mgr.route(id, Command::SetLog(self.cfg.log.clone())),
                                            notice,
                                        );
                                    }
                                }
                            });
                        });
                    });
                }

                // 第二行：终端显示分段控件 + 实时过滤搜索栏
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    theme::segmented(
                        ui,
                        p,
                        &mut self.mode,
                        &[(DisplayMode::Text, "文本"), (DisplayMode::Hex, "HEX")],
                    );
                    if ui.button("清屏").clicked() {
                        self.rx.clear();
                        self.frozen = None;
                        self.selected_text = None;
                    }
                    ui.checkbox(&mut self.autoscroll, "自动滚动");
                    ui.checkbox(&mut self.timestamps, "时间戳");
                    if transferring {
                        theme::status_pill(
                            ui,
                            "↑ 传输中 · 终端暂停",
                            p.accent,
                            p.accent.gamma_multiply(0.16),
                        );
                    }
                    ui.separator();
                    theme::segmented(
                        ui,
                        p,
                        &mut self.search_regex,
                        &[(false, "匹配"), (true, "正则")],
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text("过滤接收内容…")
                            .desired_width(210.0),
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
                                ui.colored_label(p.red, "正则无效");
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
                    ui.label(
                        egui::RichText::new(format!("{} 行匹配", hits.len()))
                            .small()
                            .color(p.text_secondary),
                    );
                    Some(hits)
                })
                .inner
            })
            .inner;

        // 底部发送卡片：先于中间接收区分配空间，彻底消除硬编码高度导致的裁切或留白
        egui::TopBottomPanel::bottom("send_bar")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                top: 8,
                ..Default::default()
            }))
            .show_inside(ui, |ui| {
                theme::card_frame(p).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let previous = self.send.clone();
                    let can_send = state == Some(SessionState::Open);
                    // 发送输入主行：输入框自适应填满剩余宽度 + 系统蓝主发送按钮
                    ui.horizontal(|ui| {
                        let input_width = (ui.available_width() - 78.0).max(120.0);
                        let input = ui.add(
                            egui::TextEdit::singleline(&mut self.send.payload)
                                .hint_text(
                                    "输入发送内容（文本支持 \\r \\n \\t \\xHH 转义，回车发送）",
                                )
                                .desired_width(input_width),
                        );
                        let enter =
                            input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if (ui
                            .add_enabled(
                                can_send,
                                theme::accent_button("发送", p.accent)
                                    .min_size(egui::vec2(68.0, 26.0)),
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
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        theme::segmented(
                            ui,
                            p,
                            &mut self.send.format,
                            &[(PayloadFormat::Text, "文本"), (PayloadFormat::Hex, "HEX")],
                        );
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
                            toggled
                                || (self.periodic && (interval_changed || self.send != previous))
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
                            "脚本发送… ●"
                        } else {
                            "脚本发送…"
                        };
                        if ui.button(script_label).clicked() {
                            self.script.open = true;
                        }
                    });
                });
            });

        // 中间接收区：圆角深/浅高对比画布，自动占满剩余全部高度
        let total = filter.as_ref().map_or(self.rx.rows(self.mode), Vec::len);
        let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| {
                theme::terminal_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    // 合并为单个 TextEdit 后行间无 item_spacing，必须将纵向间距归零，
                    // 否则 show_rows 会按 (row_height + item_spacing.y) 估算可见行数，导致底部恒留空白。
                    ui.spacing_mut().item_spacing.y = 0.0;
                    // 左键按下开始选择时冻结显示，避免新数据滚动导致选区错位；
                    // 使用只读 TextEdit 精确追踪选区文本，避免 egui 在右键按下时将选区折叠为空导致复制整屏。
                    let rx_rect = ui.available_rect_before_wrap();
                    let hovered = ui.rect_contains_pointer(rx_rect);
                    let (
                        primary_pressed,
                        primary_down,
                        primary_released,
                        secondary_pressed,
                        secondary_down,
                        secondary_clicked,
                        escape_pressed,
                    ) = ui.input(|i| {
                        (
                            i.pointer.primary_pressed(),
                            i.pointer.primary_down(),
                            i.pointer.primary_released(),
                            i.pointer.secondary_pressed(),
                            i.pointer.secondary_down(),
                            i.pointer.secondary_clicked(),
                            i.key_pressed(egui::Key::Escape),
                        )
                    });
                    if hovered && primary_pressed {
                        self.frozen = Some(FrozenView {
                            total,
                            snapshot: None,
                        });
                        self.selected_text = None;
                    }
                    let total = self.frozen.as_ref().map_or(total, |f| f.total);
                    if total == 0 {
                        ui.label(
                            egui::RichText::new(if filter.is_some() {
                                "无匹配行"
                            } else {
                                "等待接收数据…"
                            })
                            .monospace()
                            .color(p.text_secondary),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("rx")
                            .auto_shrink([false, false])
                            .stick_to_bottom(self.autoscroll && self.frozen.is_none())
                            .show_rows(ui, row_height, total, |ui, rows| {
                                ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                    let reuse = match &self.frozen {
                                        Some(frozen) if primary_down => frozen
                                            .snapshot
                                            .as_ref()
                                            .filter(|(range, job)| {
                                                *range == rows && !job.text.is_empty()
                                            })
                                            .map(|(_, job)| job.clone()),
                                        _ => None,
                                    };
                                    let job = if let Some(job) = reuse {
                                        job
                                    } else {
                                        let job =
                                            self.merge_rows(ui, rows.clone(), filter.as_deref());
                                        if let Some(frozen) = &mut self.frozen {
                                            if primary_down {
                                                frozen.snapshot = Some((rows.clone(), job.clone()));
                                            } else {
                                                // 选区已松开：不锁页内快照，滚动才能换页。
                                                frozen.snapshot = None;
                                            }
                                        }
                                        job
                                    };
                                    let mut text_ref = job.text.as_str();
                                    let mut layouter =
                                        |ui: &egui::Ui, _text: &str, wrap_width: f32| {
                                            let mut layout_job = job.clone();
                                            layout_job.wrap.max_width = wrap_width;
                                            ui.fonts(|f| f.layout_job(layout_job))
                                        };
                                    let output = egui::TextEdit::multiline(&mut text_ref)
                                        .id_salt("rx_text")
                                        .frame(false)
                                        .margin(egui::Margin::ZERO)
                                        .desired_rows(1)
                                        .desired_width(f32::INFINITY)
                                        .layouter(&mut layouter)
                                        .show(ui);
                                    if let Some(range) = output.cursor_range {
                                        let picked = range.slice_str(&job.text);
                                        if !picked.is_empty() {
                                            self.selected_text = Some(picked.to_owned());
                                        } else if !secondary_down
                                            && !secondary_pressed
                                            && !secondary_clicked
                                        {
                                            self.selected_text = None;
                                        }
                                    }
                                });
                            });
                    }
                    if hovered && secondary_clicked {
                        if let Some(text) = self.selected_text.take() {
                            ui.ctx().copy_text(text);
                            *notice = "已复制选中内容".into();
                        }
                        self.frozen = None;
                        ui.ctx().request_repaint();
                    } else if escape_pressed || (!hovered && primary_pressed) {
                        self.frozen = None;
                        self.selected_text = None;
                        ui.ctx().request_repaint();
                    } else if primary_released {
                        // 在 TextEdit 更新完选区后再处理：有选区则只丢快照以便滚动换页。
                        if let Some(frozen) = &mut self.frozen {
                            frozen.snapshot = None;
                        }
                        if self.selected_text.is_none() {
                            self.frozen = None;
                        }
                        ui.ctx().request_repaint();
                    }
                    if self.frozen.is_some() {
                        // 悬浮角标不占据 ScrollArea 上方布局空间，避免冻结/解冻时文本发生跳动。
                        ui.allocate_new_ui(
                            egui::UiBuilder::new()
                                .max_rect(rx_rect)
                                .layout(egui::Layout::right_to_left(egui::Align::TOP)),
                            |ui| {
                                theme::status_pill(
                                    ui,
                                    "⏸ 选择中已暂停 · 可滚动 · 右键复制 / Esc 恢复",
                                    p.amber,
                                    p.amber_bg,
                                );
                            },
                        );
                    }
                });
            });

        self.script
            .show(ui, &mut self.cfg.script, self.id, mgr, notice, p);
        self.transfer.show(ui.ctx(), self.id, state, mgr, notice, p);
        self.cfg != before
    }

    fn merge_rows(
        &self,
        ui: &egui::Ui,
        rows: std::ops::Range<usize>,
        filter: Option<&[usize]>,
    ) -> egui::text::LayoutJob {
        let mut merged = egui::text::LayoutJob::default();
        for (n, index) in rows.enumerate() {
            let index = filter.map_or(index, |h| h[index]);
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
        merged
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
