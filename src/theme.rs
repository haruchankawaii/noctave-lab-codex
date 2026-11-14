use crate::phosphor as egui_phosphor;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id,
    Margin, Pos2, Rect, Response, RichText, Sense, Shadow, Stroke, StrokeKind, Ui, Vec2,
};

pub const BG_CANVAS: Color32 = Color32::from_rgb(245, 247, 250);
pub const SURFACE_WHITE: Color32 = Color32::WHITE;
pub const SURFACE_SUBTLE: Color32 = Color32::from_rgb(248, 250, 252);
pub const SURFACE_MUTED: Color32 = Color32::from_rgb(241, 245, 249);

pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(226, 232, 240);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(203, 213, 225);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(15, 23, 42);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(71, 85, 105);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(100, 116, 139);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(148, 163, 184);

pub const ACCENT_BLUE: Color32 = Color32::from_rgb(22, 132, 230);
pub const ACCENT_BLUE_HOVER: Color32 = Color32::from_rgb(18, 118, 209);
pub const ACCENT_BLUE_SOFT: Color32 = Color32::from_rgb(235, 244, 255);
pub const ACCENT_BLUE_TINT: Color32 = Color32::from_rgb(219, 234, 254);
pub const ACCENT_BLUE_BORDER: Color32 = Color32::from_rgb(147, 197, 253);

pub const ACCENT_CYAN: Color32 = Color32::from_rgb(14, 165, 233);
pub const ACCENT_PURPLE: Color32 = Color32::from_rgb(124, 58, 237);
pub const ACCENT_AMBER: Color32 = Color32::from_rgb(217, 119, 6);
pub const ACCENT_GREEN: Color32 = Color32::from_rgb(22, 163, 74);

pub const NAVY_DARK: Color32 = Color32::from_rgb(15, 23, 42);
pub const PLAYHEAD_RED: Color32 = Color32::from_rgb(239, 68, 68);

thread_local! {
    static CUSTOM_FAMILIES_READY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn semibold_family() -> FontFamily {
    if CUSTOM_FAMILIES_READY.with(|c| c.get()) {
        FontFamily::Name("semibold".into())
    } else {
        FontFamily::Proportional
    }
}

pub fn bold_family() -> FontFamily {
    if CUSTOM_FAMILIES_READY.with(|c| c.get()) {
        FontFamily::Name("bold".into())
    } else {
        FontFamily::Proportional
    }
}

pub fn font_regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, semibold_family())
}

pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn text_regular(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(font_regular(size)).color(color)
}

pub fn text_semibold(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(font_semibold(size)).color(color)
}

pub fn text_bold(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(font_bold(size)).color(color)
}

pub fn text_mono(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(font_mono(size)).color(color)
}

pub fn ensure_fonts_and_style(ctx: &egui::Context) {
    let has_bold = ctx.fonts(|f| {
        f.definitions()
            .families
            .contains_key(&FontFamily::Name("bold".into()))
    });
    let key = Id::new("ux_pilot_theme_queued");
    let queued = ctx.data(|d| d.get_temp::<bool>(key).unwrap_or(false));
    if !has_bold && !queued {
        setup_fonts_and_style(ctx);
        ctx.data_mut(|d| d.insert_temp(key, true));
        ctx.request_repaint();
    }
    CUSTOM_FAMILIES_READY.with(|c| c.set(has_bold));
}

pub fn setup_fonts_and_style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let try_load = |path: &str| -> Option<Vec<u8>> { std::fs::read(path).ok() };

    if let Some(bytes) = try_load(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe_regular".into(), FontData::from_owned(bytes).into());
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "segoe_regular".into());
        }
    } else {
        fonts.font_data.insert(
            "manrope".into(),
            FontData::from_static(include_bytes!("../assets/fonts/Manrope-Regular.ttf")).into(),
        );
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "manrope".into());
        }
    }

    if let Some(bytes) = try_load(r"C:\Windows\Fonts\seguisb.ttf") {
        fonts
            .font_data
            .insert("segoe_semibold".into(), FontData::from_owned(bytes).into());
    }

    if let Some(bytes) = try_load(r"C:\Windows\Fonts\segoeuib.ttf") {
        fonts
            .font_data
            .insert("segoe_bold".into(), FontData::from_owned(bytes).into());
    }

    if let Some(bytes) = try_load(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("consolas".into(), FontData::from_owned(bytes).into());
        if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
            list.insert(0, "consolas".into());
        }
    } else {
        fonts.font_data.insert(
            "jb_mono".into(),
            FontData::from_static(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"))
                .into(),
        );
        if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
            list.insert(0, "jb_mono".into());
        }
    }

    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);

    let prop_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let mut semibold_list = Vec::new();
    if fonts.font_data.contains_key("segoe_semibold") {
        semibold_list.push("segoe_semibold".into());
    }
    for key in &prop_fallback {
        if !semibold_list.contains(key) {
            semibold_list.push(key.clone());
        }
    }
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), semibold_list);

    let mut bold_list = Vec::new();
    if fonts.font_data.contains_key("segoe_bold") {
        bold_list.push("segoe_bold".into());
    }
    for key in &prop_fallback {
        if !bold_list.contains(key) {
            bold_list.push(key.clone());
        }
    }
    fonts
        .families
        .insert(FontFamily::Name("bold".into()), bold_list);

    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::light();
    style.visuals.override_text_color = Some(TEXT_PRIMARY);
    style.visuals.panel_fill = BG_CANVAS;
    style.visuals.window_fill = SURFACE_WHITE;
    style.visuals.window_corner_radius = CornerRadius::same(12);
    style.visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    style.visuals.window_shadow = card_shadow();
    style.visuals.menu_corner_radius = CornerRadius::same(10);
    style.visuals.extreme_bg_color = SURFACE_SUBTLE;
    style.visuals.faint_bg_color = SURFACE_MUTED;
    style.visuals.widgets.noninteractive.bg_fill = SURFACE_WHITE;
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    style.visuals.widgets.inactive.bg_fill = SURFACE_WHITE;
    style.visuals.widgets.inactive.weak_bg_fill = SURFACE_WHITE;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    style.visuals.widgets.hovered.bg_fill = SURFACE_SUBTLE;
    style.visuals.widgets.hovered.weak_bg_fill = SURFACE_SUBTLE;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    style.visuals.widgets.active.bg_fill = ACCENT_BLUE_SOFT;
    style.visuals.widgets.active.weak_bg_fill = ACCENT_BLUE_SOFT;
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_BLUE_BORDER);
    style.visuals.widgets.active.corner_radius = CornerRadius::same(8);
    style.visuals.selection.bg_fill = ACCENT_BLUE_TINT;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    ctx.set_style(style);
}

pub fn card_shadow() -> Shadow {
    Shadow {
        offset: [0, 2],
        blur: 10,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(15, 23, 42, 12),
    }
}

pub fn main_card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE_WHITE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(12))
        .shadow(card_shadow())
}

pub fn inner_card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE_WHITE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
}

pub fn primary_button(ui: &mut Ui, label: &str, height: f32) -> Response {
    let font = font_semibold(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
    let width = galley.size().x + 24.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let bg = if resp.hovered() {
        ACCENT_BLUE_HOVER
    } else {
        ACCENT_BLUE
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        Color32::WHITE,
    );
    resp
}

pub fn outline_button(ui: &mut Ui, label: &str, height: f32) -> Response {
    let font = font_semibold(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), TEXT_PRIMARY);
    let width = galley.size().x + 22.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let bg = if resp.hovered() {
        SURFACE_SUBTLE
    } else {
        SURFACE_WHITE
    };
    let border = if resp.hovered() {
        BORDER_STRONG
    } else {
        BORDER_SUBTLE
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        TEXT_PRIMARY,
    );
    resp
}

pub fn active_pill_button(ui: &mut Ui, label: &str, active: bool, height: f32) -> Response {
    let font = if active {
        font_semibold(11.5)
    } else {
        font_regular(11.5)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), TEXT_PRIMARY);
    let width = galley.size().x + 20.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let bg = if active {
        ACCENT_BLUE_SOFT
    } else if resp.hovered() {
        SURFACE_SUBTLE
    } else {
        SURFACE_WHITE
    };
    let border = if active {
        ACCENT_BLUE_BORDER
    } else if resp.hovered() {
        BORDER_STRONG
    } else {
        BORDER_SUBTLE
    };
    let fg = if active { ACCENT_BLUE } else { TEXT_PRIMARY };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    resp
}

pub fn muted_outline_button(ui: &mut Ui, label: &str, height: f32) -> Response {
    let font = font_regular(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), TEXT_FAINT);
    let width = galley.size().x + 22.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), SURFACE_SUBTLE);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        TEXT_FAINT,
    );
    resp
}

pub fn dropdown_box(ui: &mut Ui, value: &str, width: f32, height: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let bg = if resp.hovered() {
        SURFACE_MUTED
    } else {
        SURFACE_SUBTLE
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        StrokeKind::Inside,
    );
    let text_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.top()),
        Pos2::new((rect.right() - 24.0).max(rect.left() + 20.0), rect.bottom()),
    );
    ui.painter().with_clip_rect(text_rect).text(
        Pos2::new(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        value,
        font_semibold(12.0),
        TEXT_PRIMARY,
    );
    ui.painter().text(
        Pos2::new(rect.right() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        egui_phosphor::regular::CARET_DOWN,
        font_regular(12.0),
        TEXT_MUTED,
    );
    resp
}

pub fn dashed_rect_stroke(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    color: Color32,
    width: f32,
) {
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let mut pts = Vec::new();
    let steps = 5;
    let push_arc = |pts: &mut Vec<Pos2>, center: Pos2, start_deg: f32, end_deg: f32| {
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let a = (start_deg + (end_deg - start_deg) * t).to_radians();
            pts.push(Pos2::new(center.x + r * a.cos(), center.y + r * a.sin()));
        }
    };
    push_arc(
        &mut pts,
        Pos2::new(rect.left() + r, rect.top() + r),
        180.0,
        270.0,
    );
    push_arc(
        &mut pts,
        Pos2::new(rect.right() - r, rect.top() + r),
        270.0,
        360.0,
    );
    push_arc(
        &mut pts,
        Pos2::new(rect.right() - r, rect.bottom() - r),
        0.0,
        90.0,
    );
    push_arc(
        &mut pts,
        Pos2::new(rect.left() + r, rect.bottom() - r),
        90.0,
        180.0,
    );
    if let Some(&first) = pts.first() {
        pts.push(first);
    }
    let shapes = egui::Shape::dashed_line(&pts, Stroke::new(width, color), 5.0, 4.0);
    painter.extend(shapes);
}

pub fn dashed_add_button(ui: &mut Ui, label: &str, width: f32, height: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let bg = if resp.hovered() {
        SURFACE_SUBTLE
    } else {
        SURFACE_WHITE
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), bg);
    dashed_rect_stroke(ui.painter(), rect.shrink(0.5), 8.0, BORDER_STRONG, 1.1);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        format!("+  {label}"),
        font_semibold(12.0),
        TEXT_SECONDARY,
    );
    resp
}
