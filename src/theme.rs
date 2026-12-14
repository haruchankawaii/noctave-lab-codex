use crate::phosphor as egui_phosphor;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Margin,
    Pos2, Rect, Response, RichText, Sense, Shadow, Stroke, StrokeKind, Ui, Vec2,
};

// UI-only palettes. Frame selection is scoped to egui's context; painting helpers
// that receive only a Painter can read the same palette on the UI thread.
pub struct Palette {
    pub canvas: Color32,
    pub panel: Color32,
    pub side: Color32,
    pub raised: Color32,
    pub line: Color32,
    pub edge: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub hover: Color32,
    pub soft: Color32,
    pub tint: Color32,
    pub outline: Color32,
    pub cyan: Color32,
    pub purple: Color32,
    pub amber: Color32,
    pub green: Color32,
    pub navy: Color32,
    pub danger: Color32,
    pub on_accent: Color32,
    pub playhead: Color32,
}

const DARK: Palette = Palette {
    canvas: Color32::from_rgb(18, 20, 25),
    panel: Color32::from_rgb(30, 33, 40),
    side: Color32::from_rgb(25, 28, 34),
    raised: Color32::from_rgb(39, 43, 52),
    line: Color32::from_rgb(43, 47, 55),
    edge: Color32::from_rgb(64, 70, 83),
    text: Color32::from_rgb(231, 233, 240),
    secondary: Color32::from_rgb(179, 184, 196),
    muted: Color32::from_rgb(156, 163, 178),
    faint: Color32::from_rgb(152, 159, 175),
    accent: Color32::from_rgb(174, 175, 255),
    hover: Color32::from_rgb(197, 198, 255),
    soft: Color32::from_rgb(50, 52, 77),
    tint: Color32::from_rgb(64, 67, 98),
    outline: Color32::from_rgb(99, 103, 150),
    cyan: Color32::from_rgb(112, 201, 196),
    purple: Color32::from_rgb(198, 161, 225),
    amber: Color32::from_rgb(237, 172, 130),
    green: Color32::from_rgb(122, 211, 181),
    navy: Color32::from_rgb(17, 19, 25),
    danger: Color32::from_rgb(240, 137, 148),
    on_accent: Color32::from_rgb(20, 22, 41),
    playhead: Color32::from_rgb(255, 189, 125),
};

const LIGHT: Palette = Palette {
    canvas: Color32::from_rgb(250, 251, 254),
    panel: Color32::from_rgb(255, 255, 255),
    side: Color32::from_rgb(241, 243, 247),
    raised: Color32::from_rgb(230, 233, 239),
    line: Color32::from_rgb(221, 225, 233),
    edge: Color32::from_rgb(203, 209, 222),
    text: Color32::from_rgb(24, 32, 51),
    secondary: Color32::from_rgb(73, 83, 104),
    muted: Color32::from_rgb(96, 106, 126),
    faint: Color32::from_rgb(104, 113, 135),
    accent: Color32::from_rgb(85, 86, 204),
    hover: Color32::from_rgb(69, 70, 179),
    soft: Color32::from_rgb(224, 228, 255),
    tint: Color32::from_rgb(214, 219, 255),
    outline: Color32::from_rgb(156, 159, 232),
    cyan: Color32::from_rgb(9, 116, 117),
    purple: Color32::from_rgb(124, 69, 154),
    amber: Color32::from_rgb(165, 83, 37),
    green: Color32::from_rgb(18, 125, 103),
    navy: Color32::from_rgb(24, 32, 51),
    danger: Color32::from_rgb(190, 55, 73),
    on_accent: Color32::from_rgb(255, 255, 255),
    playhead: Color32::from_rgb(195, 85, 19),
};

// Keep the public default color constants used by host integrations.
pub const BG_CANVAS: Color32 = DARK.canvas;
pub const SURFACE_WHITE: Color32 = DARK.panel;
pub const SURFACE_SUBTLE: Color32 = DARK.side;
pub const SURFACE_MUTED: Color32 = DARK.raised;
pub const BORDER_SUBTLE: Color32 = DARK.line;
pub const BORDER_STRONG: Color32 = DARK.edge;
pub const TEXT_PRIMARY: Color32 = DARK.text;
pub const TEXT_SECONDARY: Color32 = DARK.secondary;
pub const TEXT_MUTED: Color32 = DARK.muted;
pub const TEXT_FAINT: Color32 = DARK.faint;
pub const ACCENT_BLUE: Color32 = DARK.accent;
pub const ACCENT_BLUE_HOVER: Color32 = DARK.hover;
pub const ACCENT_BLUE_SOFT: Color32 = DARK.soft;
pub const ACCENT_BLUE_TINT: Color32 = DARK.tint;
pub const ACCENT_BLUE_BORDER: Color32 = DARK.outline;
pub const ACCENT_CYAN: Color32 = DARK.cyan;
pub const ACCENT_PURPLE: Color32 = DARK.purple;
pub const ACCENT_AMBER: Color32 = DARK.amber;
pub const ACCENT_GREEN: Color32 = DARK.green;
pub const NAVY_DARK: Color32 = DARK.navy;
pub const PLAYHEAD_RED: Color32 = DARK.danger;

thread_local! {
    static LIGHT_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn colors() -> &'static Palette {
    if is_light() { &LIGHT } else { &DARK }
}

pub fn is_light() -> bool {
    LIGHT_MODE.with(|mode| mode.get())
}

fn light_key() -> Id {
    Id::new("studio_light_mode")
}

pub fn toggle_theme(ctx: &egui::Context) {
    let light = !is_light();
    ctx.data_mut(|data| data.insert_temp(light_key(), light));
    // Change the palette at the next frame boundary, never halfway through a paint.
    ctx.request_repaint();
}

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

/// One line with egui's glyph-aware ellipsis. Use the cell boundary, not
/// the current viewport clip, so a scrolling name keeps its original layout.
pub fn cell_label(
    painter: &egui::Painter,
    origin: Pos2,
    right: f32,
    label: &str,
    font: FontId,
    color: Color32,
) {
    let width = right - origin.x;
    if width < 1.0 { return; }
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let line = painter.layout_job(job);
    painter.galley(origin - Vec2::new(0.0, line.size().y / 2.0), line, color);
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
    let light = ctx
        .data(|d| d.get_temp::<bool>(light_key()))
        .unwrap_or(false);
    LIGHT_MODE.with(|mode| mode.set(light));
    if ctx.style().visuals.dark_mode == light {
        apply_style(ctx);
    }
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

    {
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
    apply_style(ctx);
}

fn apply_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = if is_light() {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    style.visuals.hyperlink_color = colors().accent;
    style.visuals.warn_fg_color = colors().amber;
    style.visuals.error_fg_color = colors().danger;
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, colors().text);
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, colors().text);
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, colors().accent);
    style.visuals.widgets.open.bg_fill = colors().soft;
    style.visuals.widgets.open.weak_bg_fill = colors().soft;
    style.visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, colors().accent);
    style.visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, colors().outline);
    style.visuals.override_text_color = None;
    style.visuals.widgets.noninteractive.weak_bg_fill = colors().side;
    style.visuals.text_cursor.stroke = Stroke::new(1.5_f32, colors().accent);
    style.visuals.panel_fill = colors().canvas;
    style.visuals.window_fill = colors().panel;
    style.visuals.window_corner_radius = CornerRadius::same(12);
    style.visuals.window_stroke = Stroke::new(1.0_f32, colors().line);
    style.visuals.window_shadow = card_shadow();
    style.visuals.menu_corner_radius = CornerRadius::same(6);
    style.visuals.extreme_bg_color = colors().side;
    style.visuals.faint_bg_color = colors().raised;
    style.visuals.widgets.noninteractive.bg_fill = colors().panel;
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, colors().text);
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, colors().line);
    style.visuals.widgets.inactive.bg_fill = colors().panel;
    style.visuals.widgets.inactive.weak_bg_fill = colors().raised;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, colors().line);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(5);
    style.visuals.widgets.hovered.bg_fill = colors().side;
    style.visuals.widgets.hovered.weak_bg_fill = colors().soft;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, colors().edge);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(5);
    style.visuals.widgets.active.bg_fill = colors().soft;
    style.visuals.widgets.active.weak_bg_fill = colors().soft;
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, colors().outline);
    style.visuals.widgets.active.corner_radius = CornerRadius::same(5);
    style.visuals.selection.bg_fill = colors().tint;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, colors().accent);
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

/// Edge-to-edge work surfaces share the dock dividers. Only floating windows
/// need a shadow and rounded outline.
pub fn workspace_frame() -> egui::Frame {
    egui::Frame::NONE.fill(colors().canvas)
}

pub fn tool_background(ui: &Ui, rect: Rect, response: &Response, selected: bool) {
    let p = ui.painter();
    if selected || response.hovered() || response.has_focus() {
        p.rect_filled(rect, 4, if selected { colors().soft } else { colors().raised });
    }
    if response.has_focus() {
        p.rect_stroke(rect, 4, Stroke::new(1.0_f32, colors().outline), StrokeKind::Inside);
    }
}

/// Consistent track identity in the arrangement, device strip and mixer.
/// Only use the loaded instrument or track kind. User titles are free-form.
pub fn track_identity(track: &crate::model::Track) -> (&'static str, Color32) {
    use crate::model::TrackKind;
    use crate::phosphor::regular as icon;
    let c = colors();
    match track.kind {
        TrackKind::Idea => return (icon::LIGHTBULB, c.amber),
        TrackKind::Audio => return (icon::WAVEFORM, c.cyan),
        TrackKind::Midi => {}
    }
    if track.external_drum_pad.is_some() || matches!(track.native_instrument,
        Some(crate::synth::NativeInstrument::Drums(_))) {
        return (icon::METRONOME, c.cyan);
    }
    let name = track.plugin.as_ref().map(|v| v.name.as_str()).unwrap_or_default();
    let pair = |light, dark| if is_light() { light } else { dark };
    match name.trim().strip_prefix("Noctave ").unwrap_or(name) {
        "Piano" => (icon::PIANO_KEYS, c.cyan),
        "Ambient Keys" => (icon::PIANO_KEYS, pair(Color32::from_rgb(132,101,18),Color32::from_rgb(222,206,134))),
        "Guitar" => (icon::GUITAR, c.amber),
        "Bass" => (icon::PULSE, c.purple),
        "Winds" => (icon::WIND, c.accent),
        "Strings" => (icon::MUSIC_NOTES, pair(Color32::from_rgb(153,63,99),Color32::from_rgb(227,158,181))),
        "Pulse" | "Breaks" | "Cinematic Percussion" => (icon::METRONOME,
            pair(Color32::from_rgb(40,92,142),Color32::from_rgb(141,184,227))),
        "Voices" => (icon::MICROPHONE_STAGE, c.purple),
        "Atmos" => (icon::WAVES, c.green),
        "Prism" => (icon::WAVEFORM, c.accent),
        _ => (icon::PIANO_KEYS, c.accent),
    }
}

pub fn main_card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(colors().panel)
        .stroke(Stroke::new(1.0_f32, colors().line))
        .corner_radius(CornerRadius::same(12))
        .shadow(card_shadow())
}

pub fn inner_card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(colors().panel)
        .stroke(Stroke::new(1.0_f32, colors().line))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(12))
}

pub fn primary_button(ui: &mut Ui, label: &str, height: f32) -> Response {
    let font = font_semibold(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), colors().on_accent);
    let width = galley.size().x + 24.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let bg = if resp.hovered() {
        colors().hover
    } else {
        colors().accent
    };
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        colors().on_accent,
    );
    resp
}

pub fn outline_button(ui: &mut Ui, label: &str, height: f32) -> Response {
    let font = font_semibold(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), colors().text);
    let width = galley.size().x + 22.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let bg = if resp.hovered() {
        colors().side
    } else {
        colors().panel
    };
    let border = if resp.hovered() {
        colors().edge
    } else {
        colors().line
    };
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        colors().text,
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
        .layout_no_wrap(label.to_string(), font.clone(), colors().text);
    let width = galley.size().x + 20.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let bg = if active {
        colors().soft
    } else if resp.hovered() {
        colors().side
    } else {
        colors().panel
    };
    let border = if active {
        colors().outline
    } else if resp.hovered() {
        colors().edge
    } else {
        colors().line
    };
    let fg = if active {
        colors().accent
    } else {
        colors().text
    };
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(5),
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
        .layout_no_wrap(label.to_string(), font.clone(), colors().faint);
    let width = galley.size().x + 22.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(5), colors().side);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, colors().line),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        colors().faint,
    );
    resp
}

pub fn dropdown_box(ui: &mut Ui, value: &str, width: f32, height: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let bg = if resp.hovered() {
        colors().raised
    } else {
        colors().side
    };
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, colors().line),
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
        colors().text,
    );
    ui.painter().text(
        Pos2::new(rect.right() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        egui_phosphor::regular::CARET_DOWN,
        font_regular(12.0),
        colors().muted,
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
        colors().side
    } else {
        colors().panel
    };
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    dashed_rect_stroke(ui.painter(), rect.shrink(0.5), 8.0, colors().edge, 1.1);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        format!("+  {label}"),
        font_semibold(12.0),
        colors().secondary,
    );
    resp
}
