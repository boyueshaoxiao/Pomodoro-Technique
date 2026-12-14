//! 配色与全局样式。
use egui::{Color32, Context, FontFamily, FontId, Rounding, Stroke, TextStyle};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub rail: Color32,
    pub card: Color32,
    pub inset: Color32,
    pub text: Color32,
    pub sub: Color32,
    pub faint: Color32,
    pub line: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub green: Color32,
    pub green_soft: Color32,
    pub amber: Color32,
    pub amber_soft: Color32,
    pub track: Color32,
    pub shadow: Color32,
    pub dark: bool,
}

pub fn light() -> Palette {
    Palette {
        bg: Color32::from_rgb(0xF4, 0xF6, 0xF5),
        rail: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        inset: Color32::from_rgb(0xF7, 0xF9, 0xF8),
        text: Color32::from_rgb(0x1E, 0x2A, 0x26),
        sub: Color32::from_rgb(0x76, 0x87, 0x80),
        faint: Color32::from_rgb(0xA6, 0xB3, 0xAD),
        line: Color32::from_rgb(0xE7, 0xEB, 0xE9),
        accent: Color32::from_rgb(0xE9, 0x53, 0x3C),
        accent_soft: Color32::from_rgb(0xFD, 0xEC, 0xE8),
        on_accent: Color32::WHITE,
        green: Color32::from_rgb(0x2E, 0x9C, 0x6A),
        green_soft: Color32::from_rgb(0xE9, 0xF6, 0xEF),
        amber: Color32::from_rgb(0xD8, 0x9B, 0x1E),
        amber_soft: Color32::from_rgb(0xFB, 0xF3, 0xDE),
        track: Color32::from_rgb(0xDD, 0xE3, 0xE0),
        shadow: Color32::from_rgba_premultiplied(0x1A, 0x24, 0x20, 0x14),
        dark: false,
    }
}

pub fn dark() -> Palette {
    Palette {
        bg: Color32::from_rgb(0x12, 0x16, 0x14),
        rail: Color32::from_rgb(0x18, 0x1D, 0x1B),
        card: Color32::from_rgb(0x1B, 0x21, 0x1E),
        inset: Color32::from_rgb(0x20, 0x27, 0x24),
        text: Color32::from_rgb(0xE9, 0xEE, 0xEB),
        sub: Color32::from_rgb(0x92, 0xA2, 0x9B),
        faint: Color32::from_rgb(0x64, 0x72, 0x6C),
        line: Color32::from_rgb(0x28, 0x30, 0x2C),
        accent: Color32::from_rgb(0xF2, 0x6A, 0x52),
        accent_soft: Color32::from_rgb(0x35, 0x20, 0x1C),
        on_accent: Color32::from_rgb(0x1A, 0x12, 0x10),
        green: Color32::from_rgb(0x46, 0xB5, 0x82),
        green_soft: Color32::from_rgb(0x18, 0x2C, 0x22),
        amber: Color32::from_rgb(0xE0, 0xB0, 0x4A),
        amber_soft: Color32::from_rgb(0x31, 0x28, 0x16),
        track: Color32::from_rgb(0x2E, 0x37, 0x33),
        shadow: Color32::from_rgba_premultiplied(0x00, 0x00, 0x00, 0x40),
        dark: true,
    }
}

pub fn apply(ctx: &Context, p: &Palette) {
    let mut visuals = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.override_text_color = Some(p.text);
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.card;
    visuals.extreme_bg_color = p.inset;
    visuals.faint_bg_color = p.inset;
    visuals.window_stroke = Stroke::new(1.0f32, p.line);
    visuals.window_rounding = Rounding::same(14.0f32);
    visuals.menu_rounding = Rounding::same(10.0f32);
    visuals.selection.bg_fill = p.accent.gamma_multiply(0.25);
    visuals.selection.stroke = Stroke::new(1.0f32, p.accent);

    let w = &mut visuals.widgets;
    for item in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        item.rounding = Rounding::same(10.0f32);
        item.fg_stroke = Stroke::new(1.0f32, p.text);
        item.bg_stroke = Stroke::new(1.0f32, p.line);
    }
    w.noninteractive.bg_fill = p.card;
    w.inactive.bg_fill = p.inset;
    w.inactive.weak_bg_fill = p.inset;
    w.hovered.bg_fill = p.inset;
    w.hovered.weak_bg_fill = p.line;
    w.active.bg_fill = p.line;
    w.active.weak_bg_fill = p.line;
    w.open.bg_fill = p.card;

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.interact_size.y = 30.0;
    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(20.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Small, FontId::proportional(12.5)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    style.animation_time = 0.12;
    ctx.set_style(style);
}

/// 载入系统中文字体，保证界面不出现方块。
pub fn load_fonts(ctx: &Context) {
    let candidates = [
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/msyhl.ttc",
        "C:/Windows/Fonts/simhei.ttf",
        "C:/Windows/Fonts/deng.ttf",
        "C:/Windows/Fonts/simsun.ttc",
    ];
    let mut fonts = egui::FontDefinitions::default();
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "cjk".to_owned(),
                egui::FontData::from_owned(bytes),
            );
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("cjk".to_owned());
            break;
        }
    }
    ctx.set_fonts(fonts);
}

pub fn card_frame(p: &Palette) -> egui::Frame {
    egui::Frame::none()
        .fill(p.card)
        .rounding(Rounding::same(14.0f32))
        .stroke(Stroke::new(1.0f32, p.line))
        .inner_margin(egui::Margin::same(16.0))
}
