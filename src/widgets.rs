use crate::effects::{EqBand, EqFilter};
use crate::model::{ClipContent, Note};
use crate::phosphor as egui_phosphor;
use crate::tempo::TempoTimeline;
use eframe::egui::{
    Align2, Color32, CornerRadius, Id, Painter, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2,
};

use crate::theme::{self, colors};

pub fn draw_brand_logo(painter: &Painter, rect: Rect) {
    // Scope the GPU handle to this egui context, including secondary windows.
    let ctx = painter.ctx();
    let key = Id::new("noctave_symbol");
    let texture = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)).unwrap_or_else(|| {
        let icon = crate::branding::icon();
        let pixels = egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        );
        let handle = ctx.load_texture("Noctave Lab", pixels, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(key, handle.clone()));
        handle
    });
    painter.image(texture.id(), rect.expand(2.0), Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)), Color32::WHITE);
}

pub fn draw_arc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
    stroke: Stroke,
    steps: usize,
) {
    if (end_angle - start_angle).abs() < 0.01 {
        return;
    }
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = start_angle + (end_angle - start_angle) * t;
            Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect();
    painter.add(Shape::line(pts, stroke));
}

#[allow(clippy::too_many_arguments)]
pub fn draw_interactive_param_card(
    ui: &mut Ui,
    id: Id,
    width: f32,
    name: &str,
    value: &str,
    progress: f32,
    default_progress: f32,
    steps: i32,
    read_only: bool,
    pending: bool,
) -> (Option<f32>, Response) {
    let height = 58.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let entry = Rect::from_min_size(
        Pos2::new(rect.right() - 66.0, rect.top() + 23.0),
        Vec2::new(60.0, 23.0),
    );
    let drag_rect = Rect::from_min_size(rect.min, Vec2::new(width, 21.0));
    let resp = ui.interact(
        drag_rect,
        id.with("drag"),
        if read_only {
            Sense::hover()
        } else {
            Sense::click_and_drag()
        },
    );
    let mut updated = None;
    let reset_rect = Rect::from_min_size(
        Pos2::new(rect.right() - 22.0, rect.top() + 3.0),
        Vec2::new(18.0, 18.0),
    );
    let bar_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.bottom() - 10.0),
        Pos2::new(rect.right() - 10.0, rect.bottom() - 6.0),
    );
    let mut reset_clicked = false;
    if !read_only {
        if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
            && reset_rect.expand(4.0).contains(pos)
        {
            updated = Some(default_progress.clamp(0.0, 1.0));
            reset_clicked = true;
        }
        if !reset_clicked && resp.double_clicked() {
            updated = Some(default_progress.clamp(0.0, 1.0));
        } else if !reset_clicked && resp.dragged() {
            let delta = ui.input(|i| i.pointer.delta());
            let fine = if ui.input(|i| i.modifiers.shift) {
                0.2
            } else {
                1.0
            };
            let delta_norm = (delta.x - delta.y) * 0.0055 * fine;
            let drag_id = id.with("unrounded_drag_value");
            let value = ui.data_mut(|data| {
                let previous = if resp.drag_started() { progress } else {
                    data.get_temp(drag_id).unwrap_or(progress)
                };
                let value = (previous + delta_norm).clamp(0.0, 1.0);
                data.insert_temp(drag_id, value);
                value
            });
            updated = Some(value);
        }
        let bar = ui.interact(bar_rect.expand2(Vec2::new(0.0, 3.0)), id.with("bar"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if (bar.clicked() || bar.dragged()) && let Some(pos) = bar.interact_pointer_pos() {
            updated = Some(((pos.x - bar_rect.left()) / bar_rect.width()).clamp(0.0, 1.0));
        }
    }
    let p = ui.painter();
    let bg = if pending {
        colors().soft
    } else if resp.hovered() && !read_only {
        colors().panel
    } else {
        colors().side
    };
    let border = if resp.dragged() || resp.has_focus() {
        colors().accent
    } else if resp.hovered() && !read_only {
        colors().edge
    } else {
        colors().line
    };

    p.rect_filled(rect, CornerRadius::same(5), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    let title_clip = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, rect.top() + 2.0),
        Pos2::new(rect.right() - 24.0, rect.top() + 22.0),
    );
    theme::cell_label(&p.with_clip_rect(title_clip),
        Pos2::new(rect.left() + 10.0, rect.top() + 13.0),
        title_clip.right(),
        name,
        theme::font_semibold(11.0),
        if read_only { colors().muted } else { colors().secondary },
    );
    p.text(
        Pos2::new(rect.right() - 10.0, rect.top() + 13.0),
        Align2::RIGHT_CENTER,
        if read_only {
            "RO"
        } else {
            egui_phosphor::regular::ARROW_COUNTER_CLOCKWISE
        },
        if read_only {
            theme::font_mono(9.0)
        } else {
            theme::font_regular(11.0)
        },
        colors().muted,
    );

    let display_progress = updated.unwrap_or(progress).clamp(0.0, 1.0);
    let value_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 9.0, rect.top() + 24.0),
        Pos2::new(if read_only { rect.right() - 8.0 } else { entry.left() - 3.0 }, rect.top() + 44.0),
    );
    theme::cell_label(&p.with_clip_rect(value_rect),
        Pos2::new(value_rect.left(), rect.top() + 34.0),
        value_rect.right(),
        value,
        theme::font_mono(10.5),
        colors().text,
    );

    p.rect_filled(bar_rect, CornerRadius::same(2), colors().line);
    if !read_only {
        resp.clone().on_hover_text(format!("{name} · {value} · Drag to edit"));
    }
    if display_progress > 0.01 {
        let fill_w = (bar_rect.width() * display_progress).max(4.0);
        let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
        p.rect_filled(fill_rect, CornerRadius::same(2), colors().accent);
    }
    if !read_only {
        let x=bar_rect.left()+bar_rect.width()*default_progress.clamp(0.,1.);
        p.vline(x,bar_rect.expand(1.5).y_range(), Stroke::new(1.0_f32, colors().secondary));
        let mut normalized = display_progress;
        if numeric_pill(ui, id, entry, &mut normalized, 0.0..=1.0, |v| format!("{:.2}%", v * 100.0))
            .on_hover_text("Type a value from 0 to 100% of the plug-in parameter's range")
            .changed()
        {
            updated = Some(normalized);
        }
    }
    if steps > 0 {
        updated = updated.map(|value| (value * steps as f32).round() / steps as f32);
    }
    updated = updated.filter(|&value| (value - progress).abs() > f32::EPSILON);
    (updated, resp)
}

fn parse_knob_value(text: &str, display: &str) -> Option<f64> {
    let input = text.trim().to_ascii_lowercase();
    let display = display.trim().to_ascii_lowercase();
    let mut scale = 1.0;
    let mut number = input.as_str();
    for suffix in [":1", "khz", "hz", "ms", "db", "%", "st", "c", "x", "k"] {
        if let Some(value) = number.strip_suffix(suffix) {
            let expected = display.ends_with(suffix)
                || (matches!(suffix, "hz" | "khz" | "k") && (display.ends_with("hz") || display.ends_with('k')));
            if !expected {
                return None;
            }
            number = value.trim_end();
            if matches!(suffix, "k" | "khz") {
                scale = 1000.0;
            }
            break;
        }
    }
    if display.ends_with('%') {
        scale /= 100.0;
    }
    number.replace(',', ".").parse::<f64>().ok()
        .map(|value| value * scale)
        .filter(|value| value.is_finite())
}

fn numeric_pill(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    format: impl Fn(f32) -> String,
) -> Response {
    let display = format(*value);
    // The enclosing card or knob has already reserved this rectangle.
    let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect)
        .layout(egui::Layout::left_to_right(egui::Align::Center)));
    ui.spacing_mut().button_padding = Vec2::new(3.0, 2.0);
    ui.spacing_mut().interact_size = rect.size();
    ui.style_mut().text_styles.insert(egui::TextStyle::Monospace, theme::font_mono(10.0));
    ui.put(rect, egui::DragValue::new(value)
        .range(range.clone())
        .clamp_existing_to_range(false)
        .speed(f64::from(*range.end() - *range.start()) / 300.0)
        .update_while_editing(false)
        .custom_formatter(|value, _| {
            let label = format(value as f32);
            if parse_knob_value(&label, &label).is_some_and(|shown| (shown - value).abs() < 1e-6) {
                return label;
            }
            let split = label.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%').len();
            let (number, unit) = label.split_at(split);
            let (number, unit) = number.strip_suffix(":1").map_or((number, unit), |n| (n, ":1"));
            let value = if unit == "%" { value * 100.0 } else { value };
            let value = if number.starts_with('+') { format!("{value:+.3}") } else { format!("{value:.3}") };
            format!("{}{unit}", value.trim_end_matches('0').trim_end_matches('.'))
        })
        .custom_parser(|text| parse_knob_value(text, &display)))
}

#[allow(clippy::too_many_arguments)]
fn draw_interactive_knob(
    ui: &mut Ui,
    id: Id,
    col_width: f32,
    label: &str,
    normalized: f32,
    knob_radius: f32,
    default_normalized: f32,
) -> (Option<f32>, Rect) {
    let total_height = 24.0 + knob_radius * 2.0 + 30.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(col_width, total_height), Sense::hover());
    let drag_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), total_height - 24.0));
    let resp = ui.interact(drag_rect, id.with("knob"), Sense::click_and_drag());
    let mut updated = None;
    if resp.double_clicked() {
        updated = Some(default_normalized.clamp(0.0, 1.0));
    } else if resp.dragged() {
        let delta = ui.input(|i| i.pointer.delta());
        let fine = if ui.input(|i| i.modifiers.shift) {
            0.2
        } else {
            1.0
        };
        let dn = (-delta.y + delta.x * 0.5) * 0.0055 * fine;
        if dn.abs() > 0.0 {
            updated = Some((normalized + dn).clamp(0.0, 1.0));
        }
    }
    resp.clone().on_hover_text(format!("{label} · Drag to adjust · Shift for fine control · Double-click to reset"));
    let val = updated.unwrap_or(normalized).clamp(0.0, 1.0);
    let p = ui.painter();

    p.text(
        Pos2::new(rect.center().x, rect.top() + 8.0),
        Align2::CENTER_CENTER,
        label,
        theme::font_regular(10.5),
        colors().muted,
    );

    let center = Pos2::new(rect.center().x, rect.top() + 20.0 + knob_radius);
    let start_a = 135.0_f32.to_radians();
    let sweep = 270.0_f32.to_radians();
    let active_end = start_a + sweep * val;

    draw_arc(
        p,
        center,
        knob_radius + 3.0,
        start_a,
        start_a + sweep,
        Stroke::new(2.2_f32, colors().line),
        24,
    );
    if val > 0.01 {
        draw_arc(
            p,
            center,
            knob_radius + 3.0,
            start_a,
            active_end,
            Stroke::new(2.4_f32, colors().accent),
            24,
        );
    }

    let marker = start_a + sweep * default_normalized.clamp(0.0, 1.0);
    let axis = Vec2::angled(marker);
    p.line_segment([center + axis * (knob_radius + 5.0),center + axis * (knob_radius + 7.0)],
        Stroke::new(1.3_f32, colors().muted));
    p.circle_filled(center, knob_radius - 1.5, if resp.dragged(){colors().soft}else{colors().raised});
    p.circle_stroke(
        center,
        knob_radius - 1.5,
        Stroke::new(
            1.1_f32,
            if resp.hovered() || resp.dragged() {
                colors().accent
            } else {
                colors().edge
            },
        ),
    );

    let angle = start_a + sweep * val;
    let p0 = Pos2::new(
        center.x + (knob_radius * 0.25) * angle.cos(),
        center.y + (knob_radius * 0.25) * angle.sin(),
    );
    let p1 = Pos2::new(
        center.x + (knob_radius - 3.5) * angle.cos(),
        center.y + (knob_radius - 3.5) * angle.sin(),
    );
    p.line_segment([p0, p1], Stroke::new(1.8_f32, colors().text));

    let pill_w = (col_width - 2.0).clamp(42.0, 68.0);
    let pill_rect = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.bottom() - 11.0),
        Vec2::new(pill_w, 20.0),
    );
    (updated, pill_rect)
}

#[allow(clippy::too_many_arguments)]
pub fn knob_f32(
    ui: &mut Ui,
    id: Id,
    col_width: f32,
    label: &str,
    value: &mut f32,
    min: f32,
    max: f32,
    default: f32,
    radius: f32,
    fmt: impl Fn(f32) -> String,
) -> bool {
    let norm = ((*value - min) / (max - min).max(1e-6)).clamp(0.0, 1.0);
    let def_norm = ((default - min) / (max - min).max(1e-6)).clamp(0.0, 1.0);
    let before = *value;
    let (changed_norm, pill) =
        draw_interactive_knob(ui, id, col_width, label, norm, radius, def_norm);
    if let Some(n) = changed_norm {
        *value = min + (max - min) * n;
    }
    numeric_pill(ui, id, pill, value, min..=max, fmt)
        .on_hover_text(format!("Click to type {label}"));
    before != *value
}

#[allow(clippy::too_many_arguments)]
pub fn knob_log_hz(
    ui: &mut Ui,
    id: Id,
    col_width: f32,
    label: &str,
    freq: &mut f32,
    min_hz: f32,
    max_hz: f32,
    default_hz: f32,
    radius: f32,
) -> bool {
    let log_min = min_hz.max(10.0).ln();
    let log_max = max_hz.max(min_hz + 1.0).ln();
    let norm = ((freq.clamp(min_hz, max_hz).ln() - log_min) / (log_max - log_min)).clamp(0.0, 1.0);
    let def_norm =
        ((default_hz.clamp(min_hz, max_hz).ln() - log_min) / (log_max - log_min)).clamp(0.0, 1.0);
    let before = *freq;
    let (changed_norm, pill) =
        draw_interactive_knob(ui, id, col_width, label, norm, radius, def_norm);
    if let Some(n) = changed_norm {
        *freq = (log_min + (log_max - log_min) * n).exp();
    }
    numeric_pill(ui, id, pill, freq, min_hz..=max_hz, |v| format!("{v:.1} Hz"))
        .on_hover_text(format!("Click to type {label} in Hz. kHz also accepted."));
    before != *freq
}

fn eval_eq_response_db(bands: &[EqBand; 8], freq: f32) -> f32 {
    let log_f = freq.max(10.0).log10();
    let mut db = 0.0_f32;
    for b in bands {
        if !b.enabled {
            continue;
        }
        let log_b = b.frequency_hz.clamp(20.0, 22000.0).log10();
        let diff = log_f - log_b;
        let q = b.q.clamp(0.2, 12.0);
        match b.filter {
            EqFilter::HighPass => {
                if freq < b.frequency_hz {
                    let oct = (b.frequency_hz / freq.max(10.0)).log2();
                    db -= (oct * 12.0).min(24.0);
                }
            }
            EqFilter::LowPass => {
                if freq > b.frequency_hz {
                    let oct = (freq / b.frequency_hz.max(20.0)).log2();
                    db -= (oct * 12.0).min(24.0);
                }
            }
            EqFilter::LowShelf => {
                let s = 1.0 / (1.0 + (diff * 4.5 * q.sqrt()).exp());
                db += b.gain_db * s;
            }
            EqFilter::HighShelf => {
                let s = 1.0 / (1.0 + (-diff * 4.5 * q.sqrt()).exp());
                db += b.gain_db * s;
            }
            EqFilter::Bell => {
                let w = 0.28 / q.sqrt();
                db += b.gain_db * (-(diff / w).powi(2)).exp();
            }
        }
    }
    db.clamp(-18.0, 18.0)
}

pub fn draw_interactive_eq_graph(
    ui: &mut Ui,
    bands: &mut [EqBand; 8],
    active_band: &mut usize,
    width: f32,
    height: f32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
    let plot = rect.shrink2(Vec2::new(4.0, 6.0));
    let log_min = 20.0_f32.log10();
    let log_max = 20000.0_f32.log10();

    let mut changed = false;
    let freq_to_x = |f: f32| -> f32 {
        let t = ((f.clamp(20.0, 20000.0).log10() - log_min) / (log_max - log_min)).clamp(0.0, 1.0);
        plot.left() + plot.width() * t
    };
    let db_to_y = |db: f32| -> f32 {
        let norm = 0.5 - (db / 36.0);
        plot.top() + plot.height() * norm.clamp(0.05, 0.95)
    };

    if resp.clicked()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let mut best_i = *active_band;
        let mut best_d = f32::MAX;
        for (i, b) in bands.iter().enumerate() {
            let bx = freq_to_x(b.frequency_hz);
            let by = db_to_y(if matches!(b.filter, EqFilter::HighPass | EqFilter::LowPass) {
                0.0
            } else {
                b.gain_db
            });
            let d = pos.distance(Pos2::new(bx, by));
            if d < best_d {
                best_d = d;
                best_i = i;
            }
        }
        *active_band = best_i;
    }

    if resp.dragged()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let b = &mut bands[*active_band.min(&mut 7)];
        let tx = ((pos.x - plot.left()) / plot.width().max(1.0)).clamp(0.0, 1.0);
        let new_f = 10.0_f32.powf(log_min + (log_max - log_min) * tx);
        let ty = ((pos.y - plot.top()) / plot.height().max(1.0)).clamp(0.05, 0.95);
        let new_db = ((0.5 - ty) * 36.0).clamp(-15.0, 15.0);
        b.frequency_hz = new_f;
        if !matches!(b.filter, EqFilter::HighPass | EqFilter::LowPass) {
            b.gain_db = new_db;
        }
        b.enabled = true;
        changed = true;
    }

    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(5), colors().side);
    p.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, colors().line),
        StrokeKind::Inside,
    );

    for f in [100.0_f32, 500.0, 2000.0, 8000.0] {
        let x = freq_to_x(f);
        p.line_segment(
            [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
            Stroke::new(0.8_f32, colors().line),
        );
    }

    let mid_y = plot.center().y;
    p.line_segment(
        [Pos2::new(plot.left(), mid_y), Pos2::new(plot.right(), mid_y)],
        Stroke::new(1.0_f32, colors().line),
    );

    let samples = 64;
    let curve_pts: Vec<Pos2> = (0..=samples)
        .map(|i| {
            let t = i as f32 / samples as f32;
            let f = 10.0_f32.powf(log_min + (log_max - log_min) * t);
            let db = eval_eq_response_db(bands, f);
            Pos2::new(plot.left() + plot.width() * t, db_to_y(db))
        })
        .collect();

    let fill_color = Color32::from_rgba_unmultiplied(22, 132, 230, 24);
    for pair in curve_pts.windows(2) {
        let a = pair[0];
        let b = pair[1];
        let poly = vec![
            a,
            b,
            Pos2::new(b.x, plot.bottom()),
            Pos2::new(a.x, plot.bottom()),
        ];
        p.add(Shape::convex_polygon(poly, fill_color, Stroke::NONE));
    }
    p.add(Shape::line(curve_pts, Stroke::new(2.0_f32, colors().accent)));

    for (i, b) in bands.iter().enumerate() {
        let bx = freq_to_x(b.frequency_hz);
        let by = db_to_y(if matches!(b.filter, EqFilter::HighPass | EqFilter::LowPass) {
            0.0
        } else {
            b.gain_db
        });
        let pos = Pos2::new(bx, by);
        if i == *active_band {
            p.circle_filled(pos, 7.0, Color32::from_rgba_unmultiplied(22, 132, 230, 42));
            p.circle_filled(pos, 4.0, colors().accent);
        } else if b.enabled {
            p.circle_filled(pos, 3.4, colors().panel);
            p.circle_stroke(pos, 3.4, Stroke::new(1.5_f32, colors().accent));
        } else {
            p.circle_filled(pos, 2.8, colors().faint);
        }
    }
    changed
}

pub fn draw_reverb_waveform_params(
    ui: &mut Ui,
    width: f32,
    height: f32,
    decay_seconds: f32,
    damping: f32,
    predelay_ms: f32,
    mix: f32,
) {
    let (rect, _resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let p = ui.painter();

    p.rect_filled(rect, CornerRadius::same(5), colors().side);
    p.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, colors().line),
        StrokeKind::Inside,
    );

    let inner = rect.shrink2(Vec2::new(10.0, 8.0));
    let bar_count = 48;
    let step = inner.width() / bar_count as f32;
    let cy = inner.center().y;
    let gap_frac = (predelay_ms / 180.0).clamp(0.03, 0.22);
    let decay_rate = 6.0 / decay_seconds.clamp(0.2, 12.0).sqrt();
    let gain_scale = 0.4 + mix.clamp(0.0, 1.0) * 0.6;

    for i in 0..bar_count {
        let t = i as f32 / (bar_count - 1) as f32;
        let env = if t < gap_frac {
            0.08
        } else {
            let x = (t - gap_frac) / (1.0 - gap_frac).max(0.1);
            (1.0 - x * 0.65) * (0.2 + 0.8 * (-decay_rate * x).exp())
        };
        let mod_wave = 0.65 + 0.35 * ((i as f32 * (2.2 - damping * 0.8)).sin().abs());
        let half_h = (inner.height() * 0.46 * env * mod_wave * gain_scale).max(2.0);
        let x = inner.left() + i as f32 * step + step * 0.45;
        let color = if t < gap_frac + 0.35 {
            colors().accent
        } else {
            colors().outline
        };
        p.line_segment(
            [Pos2::new(x, cy - half_h), Pos2::new(x, cy + half_h)],
            Stroke::new(1.6_f32, color),
        );
    }
}

pub fn draw_compressor_graph_params(
    ui: &mut Ui,
    width: f32,
    height: f32,
    threshold_db: f32,
    ratio: f32,
    makeup_db: f32,
) {
    let (rect, _resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let p = ui.painter();

    p.rect_filled(rect, CornerRadius::same(5), colors().side);
    p.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, colors().line),
        StrokeKind::Inside,
    );

    let plot = rect.shrink2(Vec2::new(10.0, 10.0));
    let start_pt = Pos2::new(plot.left(), plot.bottom());
    let tr = Pos2::new(plot.right(), plot.top());
    p.line_segment([start_pt, tr], Stroke::new(1.0_f32, colors().line));

    let thresh_norm = ((threshold_db + 48.0) / 48.0).clamp(0.12, 0.88);
    let ratio_clamped = ratio.clamp(1.0, 20.0);
    let makeup_lift = (makeup_db / 48.0).clamp(-0.1, 0.25);

    let eval_out = |in_norm: f32| -> f32 {
        let out = if in_norm <= thresh_norm {
            in_norm
        } else {
            thresh_norm + (in_norm - thresh_norm) / ratio_clamped
        };
        (out + makeup_lift).clamp(0.02, 0.98)
    };

    let p0 = Pos2::new(plot.left(), plot.bottom() - plot.height() * eval_out(0.0));
    let knee_pt = Pos2::new(
        plot.left() + plot.width() * thresh_norm,
        plot.bottom() - plot.height() * eval_out(thresh_norm),
    );
    let end_pt = Pos2::new(plot.right(), plot.bottom() - plot.height() * eval_out(1.0));

    let fill_color = Color32::from_rgba_unmultiplied(22, 132, 230, 18);
    p.add(Shape::convex_polygon(
        vec![
            p0,
            knee_pt,
            Pos2::new(knee_pt.x, plot.bottom()),
            Pos2::new(p0.x, plot.bottom()),
        ],
        fill_color,
        Stroke::NONE,
    ));
    p.add(Shape::convex_polygon(
        vec![
            knee_pt,
            end_pt,
            Pos2::new(end_pt.x, plot.bottom()),
            Pos2::new(knee_pt.x, plot.bottom()),
        ],
        fill_color,
        Stroke::NONE,
    ));

    p.add(Shape::line(vec![p0, knee_pt, end_pt], Stroke::new(2.0_f32, colors().accent)));
    p.circle_filled(knee_pt, 3.2, colors().accent);

    p.text(
        Pos2::new(plot.left() + 4.0, plot.bottom() - 2.0),
        Align2::LEFT_BOTTOM,
        format!("{:.0} dB · {:.1}:1", threshold_db, ratio),
        theme::font_mono(9.5),
        colors().text,
    );
}

pub fn clip_waveform_peaks(clip: &crate::model::Clip, bpm: f64, duration: f64) -> &[f32] {
    let ClipContent::Audio { peaks, source_duration_seconds, .. } = &clip.content else { return &[] };
    if *source_duration_seconds <= 0.0 { return peaks; }
    let start = clip.source_offset_beats * 60.0 / bpm;
    let scale = peaks.len() as f64 / source_duration_seconds;
    let first = ((start * scale).floor() as usize).min(peaks.len());
    let end = (((start + duration) * scale).ceil() as usize).clamp(first, peaks.len());
    &peaks[first..end]
}

pub fn draw_clip_card(
    painter: &Painter,
    rect: Rect,
    clip: &crate::model::Clip,
    bpm: f64,
    timeline: &TempoTimeline,
    active: bool,
    is_idea: bool,
) {
    let content = &clip.content;
    let accent = if is_idea {
        colors().purple
    } else if matches!(content, ClipContent::Audio { .. }) {
        colors().cyan
    } else {
        colors().accent
    };
    draw_track_clip(painter, rect, clip, bpm, timeline, active, accent);
}

pub(crate) fn draw_track_clip(
    painter: &Painter, rect: Rect, clip: &crate::model::Clip, bpm: f64,
    timeline: &TempoTimeline, active: bool, accent: Color32,
) {
    let (title, content, locked) = (&clip.name, &clip.content, clip.locked);
    let bg = egui::Rgba::from(colors().canvas);
    let tinted = egui::lerp(bg..=egui::Rgba::from(accent), if active { 0.19 } else { 0.08 });
    let bg = Color32::from(tinted);
    painter.rect_filled(rect, 3, bg);
    painter.hline((rect.left()+1.0)..=(rect.right()-1.0),rect.top()+0.8,Stroke::new(1.5_f32, accent));
    if active {
        painter.rect_stroke(rect, 3, Stroke::new(1.5_f32, accent), StrokeKind::Inside);
    }

    let visible = rect.intersect(painter.clip_rect());
    let title_clip = Rect::from_min_max(
        Pos2::new(visible.left() + 5.0, rect.top() + 1.0),
        Pos2::new(visible.right() - 5.0, (rect.top() + 15.0).min(rect.bottom())),
    );
    let title_label = if locked {
        format!("{} {title}", egui_phosphor::regular::LOCK_SIMPLE)
    } else {
        title.to_string()
    };
    if title_clip.width() >= 14.0 && title_clip.is_positive() {
        theme::cell_label(
            &painter.with_clip_rect(title_clip),
            Pos2::new(visible.left() + 7.0, rect.top() + 8.0),
            title_clip.right(),
            &title_label,
            theme::font_semibold(10.5),
            accent,
        );
    }

    let body = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + 15.0),
        Pos2::new(rect.right(), rect.bottom() - 4.0),
    );
    if body.width() <= 6.0 || body.height() <= 4.0 {
        return;
    }

    match content {
        ClipContent::Midi { .. } => {
            draw_midi_notes_preview(painter, body, &clip.effective_notes(), clip.length_beats, accent);
        }
        ClipContent::Audio { peaks, source_duration_seconds, .. } => {
            if *source_duration_seconds <= 0.0 {
                draw_waveform_peaks_preview(painter, body, peaks, accent);
            } else {
                let source_start = clip.source_offset_beats * 60.0 / bpm;
                let timeline_start = timeline.seconds_at_beat(clip.start_beat);
                let peak_count_per_second = peaks.len() as f64 / source_duration_seconds;
                let peak_index_at = |fraction: f64| {
                    let beat = clip.start_beat + fraction * clip.length_beats;
                    let seconds = source_start + timeline.seconds_at_beat(beat) - timeline_start;
                    (seconds * peak_count_per_second).max(0.0)
                };
                draw_waveform_columns(painter, body, peaks, accent, peak_index_at);
            }
        }
    }
}

pub fn draw_midi_notes_preview(
    painter: &Painter,
    body: Rect,
    notes: &[Note],
    length_beats: f64,
    color: Color32,
) {
    if notes.is_empty() {
        return;
    }
    let min_p = notes.iter().map(|n| n.pitch).min().unwrap_or(48);
    let max_p = notes
        .iter()
        .map(|n| n.pitch)
        .max()
        .unwrap_or(72)
        .max(min_p.saturating_add(12));
    let span = (max_p - min_p).max(12) as f32;
    let p_clip = painter.with_clip_rect(body);
    for note in notes {
        let x0 = body.left() + body.width() * (note.start_beat / length_beats) as f32;
        let x1 = body.left()
            + body.width() * ((note.start_beat + note.length_beats) / length_beats) as f32;
        let y_norm = 1.0 - (note.pitch - min_p) as f32 / span;
        let y = body.top() + y_norm * (body.height() - 3.0).max(2.0);
        let nr = Rect::from_min_max(
            Pos2::new(x0.max(body.left()), y),
            Pos2::new((x1.max(x0 + 2.5)).min(body.right()), (y + 2.8).min(body.bottom())),
        );
        p_clip.rect_filled(nr, CornerRadius::same(1), color);
    }
}

pub fn draw_waveform_peaks_preview(
    painter: &Painter,
    body: Rect,
    peaks: &[f32],
    color: Color32,
) {
    draw_waveform_columns(painter, body, peaks, color, |fraction| fraction * peaks.len() as f64);
}

fn draw_waveform_columns(
    painter: &Painter,
    body: Rect,
    peaks: &[f32],
    color: Color32,
    peak_index_at: impl Fn(f64) -> f64,
) {
    let visible = body.intersect(painter.clip_rect());
    if !visible.is_positive() {
        return;
    }
    let p_clip = painter.with_clip_rect(visible);
    let cy = body.center().y;
    let step = 3.2_f32;
    if peaks.is_empty() {
        p_clip.line_segment(
            [Pos2::new(visible.left(), cy), Pos2::new(visible.right(), cy)],
            Stroke::new(1.0_f32, color.gamma_multiply(0.5)),
        );
        return;
    }
    let first_visible = ((visible.left() - body.left()) / step).floor() as usize;
    let end_visible = ((visible.right() - body.left()) / step).ceil() as usize;
    for i in first_visible..end_visible {
        let left = i as f32 * step;
        let right = (left + step).min(body.width());
        let x = body.left() + (left + right) * 0.5;
        let first = (peak_index_at(f64::from(left / body.width())).floor() as usize).min(peaks.len());
        let end = (peak_index_at(f64::from(right / body.width())).ceil() as usize).clamp(first, peaks.len());
        let amp = peaks[first..end].iter().copied().fold(0.0, f32::max).clamp(0.05, 1.0);
        let h = (body.height() * 0.46 * amp).max(1.5);
        p_clip.line_segment(
            [Pos2::new(x, cy - h), Pos2::new(x, cy + h)],
            Stroke::new(1.4_f32, color),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub fn icon_badge(
    painter: &Painter,
    rect: Rect,
    bg: Color32,
    border: Option<Color32>,
    icon: &str,
    icon_color: Color32,
    icon_size: f32,
    radius: u8,
) {
    painter.rect_filled(rect, CornerRadius::same(radius), bg);
    if let Some(b) = border {
        painter.rect_stroke(
            rect,
            CornerRadius::same(radius),
            Stroke::new(1.0_f32, b),
            StrokeKind::Inside,
        );
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        theme::font_regular(icon_size),
        icon_color,
    );
}
