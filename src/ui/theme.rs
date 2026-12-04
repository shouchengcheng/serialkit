use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            Self::Dark => Palette {
                window_bg: Color32::from_rgb(28, 28, 30),
                chrome_bg: Color32::from_rgb(34, 34, 38),
                sidebar_bg: Color32::from_rgb(32, 32, 36),
                card_bg: Color32::from_rgb(40, 40, 44),
                terminal_bg: Color32::from_rgb(18, 18, 20),
                control_bg: Color32::from_rgb(48, 48, 52),
                control_hover: Color32::from_rgb(58, 58, 63),
                control_active: Color32::from_rgb(68, 68, 74),
                segment_track: Color32::from_rgb(24, 24, 27),
                segment_active: Color32::from_rgb(64, 64, 70),
                hairline: Color32::from_rgb(58, 58, 62),
                subtle_border: Color32::from_rgb(48, 48, 52),
                text_primary: Color32::from_rgb(242, 242, 247),
                text_secondary: Color32::from_rgb(152, 152, 157),
                accent: Color32::from_rgb(10, 132, 255),
                green: Color32::from_rgb(48, 209, 88),
                green_fill: Color32::from_rgb(36, 138, 61),
                red: Color32::from_rgb(255, 69, 58),
                red_fill: Color32::from_rgb(200, 52, 48),
                amber: Color32::from_rgb(255, 159, 10),
                amber_bg: Color32::from_rgba_unmultiplied(255, 159, 10, 28),
            },
            Self::Light => Palette {
                window_bg: Color32::from_rgb(242, 242, 247),
                chrome_bg: Color32::from_rgb(248, 248, 250),
                sidebar_bg: Color32::from_rgb(236, 236, 241),
                card_bg: Color32::from_rgb(255, 255, 255),
                terminal_bg: Color32::from_rgb(255, 255, 255),
                control_bg: Color32::from_rgb(255, 255, 255),
                control_hover: Color32::from_rgb(235, 235, 240),
                control_active: Color32::from_rgb(225, 225, 231),
                segment_track: Color32::from_rgb(228, 228, 234),
                segment_active: Color32::from_rgb(255, 255, 255),
                hairline: Color32::from_rgb(209, 209, 214),
                subtle_border: Color32::from_rgb(220, 220, 225),
                text_primary: Color32::from_rgb(28, 28, 30),
                text_secondary: Color32::from_rgb(110, 110, 115),
                accent: Color32::from_rgb(0, 122, 255),
                green: Color32::from_rgb(36, 138, 61),
                green_fill: Color32::from_rgb(40, 167, 69),
                red: Color32::from_rgb(215, 0, 21),
                red_fill: Color32::from_rgb(215, 58, 54),
                amber: Color32::from_rgb(178, 98, 0),
                amber_bg: Color32::from_rgba_unmultiplied(255, 159, 10, 32),
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub window_bg: Color32,
    pub chrome_bg: Color32,
    pub sidebar_bg: Color32,
    pub card_bg: Color32,
    pub terminal_bg: Color32,
    pub control_bg: Color32,
    pub control_hover: Color32,
    pub control_active: Color32,
    pub segment_track: Color32,
    pub segment_active: Color32,
    pub hairline: Color32,
    pub subtle_border: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub accent: Color32,
    pub green: Color32,
    pub green_fill: Color32,
    pub red: Color32,
    pub red_fill: Color32,
    pub amber: Color32,
    pub amber_bg: Color32,
}

pub fn apply(ctx: &egui::Context, mode: ThemeMode) {
    let p = mode.palette();
    let mut style = (*ctx.style()).clone();

    // 字阶与光学层次（Apple HIG 桌面端比例）
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(16.5, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.5, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(13.0, FontFamily::Monospace),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );

    // 留白与交互目标尺寸
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.window_margin = Margin::same(14);
    style.spacing.interact_size.y = 26.0;
    style.spacing.combo_width = 110.0;
    style.animation_time = 0.14;

    let mut v = match mode {
        ThemeMode::Dark => egui::Visuals::dark(),
        ThemeMode::Light => egui::Visuals::light(),
    };
    v.panel_fill = p.window_bg;
    v.window_fill = p.card_bg;
    v.faint_bg_color = p.chrome_bg;
    v.extreme_bg_color = p.terminal_bg;
    v.override_text_color = Some(p.text_primary);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_stroke = Stroke::new(1.0_f32, p.hairline);
    v.window_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if mode == ThemeMode::Dark { 110 } else { 36 }),
    };

    v.selection.bg_fill = p.accent.gamma_multiply(0.32);
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);

    let r = CornerRadius::same(7);
    v.widgets.noninteractive.bg_fill = p.chrome_bg;
    v.widgets.noninteractive.weak_bg_fill = p.chrome_bg;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.subtle_border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_secondary);
    v.widgets.noninteractive.corner_radius = r;

    v.widgets.inactive.bg_fill = p.control_bg;
    v.widgets.inactive.weak_bg_fill = p.control_bg;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.hairline);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.inactive.corner_radius = r;

    v.widgets.hovered.bg_fill = p.control_hover;
    v.widgets.hovered.weak_bg_fill = p.control_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent.gamma_multiply(0.75));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.hovered.corner_radius = r;
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = p.control_active;
    v.widgets.active.weak_bg_fill = p.control_active;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.active.corner_radius = r;
    v.widgets.active.expansion = 0.0;

    v.widgets.open.bg_fill = p.control_hover;
    v.widgets.open.weak_bg_fill = p.control_hover;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.open.corner_radius = r;

    style.visuals = v;
    ctx.set_style(style);
}

pub fn card_frame(p: Palette) -> egui::Frame {
    egui::Frame::NONE
        .fill(p.card_bg)
        .stroke(Stroke::new(1.0_f32, p.subtle_border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(10, 8))
}

pub fn terminal_frame(p: Palette) -> egui::Frame {
    egui::Frame::NONE
        .fill(p.terminal_bg)
        .stroke(Stroke::new(1.0_f32, p.hairline))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(10))
}

pub fn accent_button(text: &str, fill: Color32) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.to_owned())
            .color(Color32::WHITE)
            .strong(),
    )
    .fill(fill)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(7))
}

/// Apple 风格分段控件：将常见二选一/多选一操作收敛为单次点击。
pub fn segmented<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    p: Palette,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    egui::Frame::NONE
        .fill(p.segment_track)
        .stroke(Stroke::new(1.0_f32, p.subtle_border))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for &(value, label) in options {
                    let selected = *current == value;
                    let text = if selected {
                        egui::RichText::new(label).color(p.text_primary).strong()
                    } else {
                        egui::RichText::new(label).color(p.text_secondary)
                    };
                    let btn = egui::Button::new(text)
                        .fill(if selected {
                            p.segment_active
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if selected {
                            Stroke::new(1.0_f32, p.hairline)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(5))
                        .min_size(egui::vec2(40.0, 22.0));
                    if ui.add(btn).clicked() && !selected {
                        *current = value;
                        changed = true;
                    }
                }
            });
        });
    changed
}

pub fn status_pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    egui::Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).small().color(fg).strong());
        });
}
