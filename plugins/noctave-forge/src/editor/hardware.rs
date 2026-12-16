//! Reusable hardware controls. All marks, switches, meters and needles are
//! interactive widgets in the same coordinate system as the artwork.
use super::*;
pub(super) const BLACK: C = C::from_rgb(14, 15, 19);
pub(super) const GOLD: C = C::from_rgb(249, 192, 118);
pub(super) const GREEN: C = C::from_rgb(107, 220, 175);
pub(super) fn rect(ui: &Ui, x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(ui.max_rect().min + vec2(x, y), vec2(w, h))
}
pub(super) fn child(ui: &mut Ui, x: f32, y: f32, w: f32, h: f32) -> Ui {
    ui.new_child(
        UiBuilder::new()
            .id_salt(("placement", x as i32, y as i32))
            .max_rect(rect(ui, x, y, w, h)),
    )
}
pub(super) fn text(ui: &Ui, x: f32, y: f32, align: Align2, label: &str, size: f32, c: C) {
    ui.painter().text(
        ui.max_rect().min + vec2(x, y),
        align,
        label,
        FontId::proportional(size),
        c,
    );
}
pub(super) fn left(ui: &Ui, x: f32, y: f32, label: &str, size: f32, c: C) {
    text(ui, x, y, Align2::LEFT_CENTER, label, size, c);
}
pub(super) fn center(ui: &Ui, x: f32, y: f32, label: &str, size: f32, c: C) {
    text(ui, x, y, Align2::CENTER_CENTER, label, size, c);
}
pub(super) fn rule(ui: &Ui, x: f32, y: f32, w: f32) {
    ui.painter().hline(
        rect(ui, x, y, w, 1.).x_range(),
        ui.max_rect().top() + y,
        Stroke::new(1f32, LINE),
    );
}
pub(super) fn gradient(g: &Painter, r: Rect, a: C, b: C) {
    let mut m = Mesh::default();
    for (pos, c) in [
        (r.left_top(), a),
        (r.right_top(), a),
        (r.left_bottom(), b),
        (r.right_bottom(), b),
    ] {
        m.colored_vertex(pos, c)
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 2, 3);
    g.add(m);
}
pub(super) fn rack(ui: &Ui, y: f32, h: f32) {
    let g = ui.painter();
    let r = rect(ui, 0., y, 750., h);
    g.rect_filled(r, 5., C::from_gray(10));
    gradient(
        g,
        r.shrink(2.),
        C::from_rgb(48, 51, 60),
        C::from_rgb(29, 31, 37),
    );
    g.hline(
        r.shrink(3.).x_range(),
        r.top() + 2.,
        Stroke::new(1f32, C::from_gray(81)),
    );
    g.hline(
        r.shrink(2.).x_range(),
        r.bottom() - 2.,
        Stroke::new(1f32, C::from_gray(12)),
    );
    for x in [r.left() + 11., r.right() - 11.] {
        let rail = Rect::from_min_max(pos2(x - 9., r.top() + 2.), pos2(x + 9., r.bottom() - 3.));
        gradient(g, rail, C::from_rgb(53, 56, 64), C::from_rgb(21, 23, 28));
        let notch = Rect::from_center_size(rail.center(), vec2(6., 20.));
        g.rect(
            notch,
            3.,
            BLACK,
            Stroke::new(1f32, C::from_white_alpha(19)),
            StrokeKind::Outside,
        );
        let inner = if x < r.center().x { x + 10. } else { x - 10. };
        g.vline(
            inner,
            r.shrink(2.).y_range(),
            Stroke::new(1f32, C::from_black_alpha(140)),
        );
        g.vline(
            inner + 1.,
            r.shrink(2.).y_range(),
            Stroke::new(1f32, C::from_white_alpha(14)),
        );
        for y in [r.top() + 13., r.bottom() - 13.] {
            let c = pos2(x, y);
            g.circle_filled(c + vec2(0., 1.), 5., C::from_white_alpha(33));
            g.circle(
                c,
                4.6,
                C::from_gray(54),
                Stroke::new(1f32, C::from_gray(12)),
            );
            g.circle_filled(c - vec2(0.6, 0.6), 3.4, C::from_gray(90));
            g.circle_filled(c - vec2(1.1, 1.1), 2.7, C::from_gray(111));
            for vx in [-1., 1.] {
                let d = vec2(vx * 1.8, 1.8);
                g.line_segment([c - d, c + d], Stroke::new(1.2f32, BLACK));
            }
        }
    }
}
pub(super) fn art(ui: &Ui, idx: usize) -> TextureHandle {
    let key = Id::new(("forge-art-11", idx));
    if let Some(h) = ui.ctx().data(|d| d.get_temp::<TextureHandle>(key)) {
        return h;
    }
    let (bytes, size): (&[u8], u32) = match idx {
        0 => (include_bytes!("../../heads.png"), 1254),
        1 => (include_bytes!("../../speaker.png"), 440),
        2 => (include_bytes!("../../pedals.png"), 900),
        _ => (include_bytes!("../../head.png"), 1200),
    };
    let im = image::load_from_memory(bytes)
        .expect("Forge artwork")
        .resize(size, size, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let h = ui.ctx().load_texture(
        format!("forge-{idx}"),
        ColorImage::from_rgba_unmultiplied(
            [im.width() as usize, im.height() as usize],
            im.as_raw(),
        ),
        TextureOptions::LINEAR,
    );
    ui.ctx().data_mut(|d| d.insert_temp(key, h.clone()));
    h
}
pub(super) fn button(
    ui: &mut Ui,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    name: &str,
    on: bool,
) -> Response {
    let r = rect(ui, x, y, w, h);
    let res = ui
        .interact(r, ui.id().with(("btn", x as i32, y as i32)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hot = res.hovered() || res.has_focus();
    let (fill, fg) = if on {
        (if hot { C::from_rgb(202, 200, 255) } else { ACC }, BLACK)
    } else if hot {
        (C::from_rgb(62, 65, 77), C::WHITE)
    } else {
        (C::from_rgb(40, 43, 52), TEXT)
    };
    ui.painter().rect(
        r,
        4.,
        fill,
        Stroke::new(
            1f32,
            if hot {
                ACC
            } else if on {
                fill
            } else {
                C::from_rgb(58, 61, 71)
            },
        ),
        StrokeKind::Inside,
    );
    let text = ui
        .painter()
        .layout_no_wrap(name.to_string(), FontId::proportional(12.3), fg);
    if text.size().x > w - 8. {
        let font_size = (12.3 * (w - 8.) / text.size().x).max(10.);
        ui.painter().with_clip_rect(r.shrink(2.)).text(
            r.center(),
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(font_size),
            fg,
        );
        return res.on_hover_text(name);
    }
    ui.painter()
        .galley(r.center() - text.size() * 0.5, text, fg);
    res
}
pub(super) fn toggle(ui: &mut Ui, p: &mut Patch, x: f32, y: f32, w: f32, i: usize, label: &str) {
    if button(ui, x, y, w, 25., label, p.ix(i) > 0).clicked() {
        p.put(i, if p.ix(i) > 0 { 0. } else { 1. })
    }
}
pub(super) fn tabs(ui: &mut Ui, x: f32, y: f32, labels: &[&str], width: f32, index: &mut usize) {
    for (j, label) in labels.iter().enumerate() {
        if button(
            ui,
            x + j as f32 * (width + 4.),
            y,
            width,
            26.,
            label,
            *index == j,
        )
        .clicked()
        {
            *index = j
        }
    }
}
pub(super) fn choose(ui: &mut Ui, p: &mut Patch, i: usize, x: f32, y: f32, w: f32) {
    let mut sub = child(ui, x, y, w, 25.);
    sub.spacing_mut().interact_size.y = 25.;
    sub.spacing_mut().combo_width = w;
    let opts = options(i);
    ComboBox::from_id_salt(i)
        .width(w)
        .height(310.)
        .selected_text(PARAMS[i].display(p.0[i]))
        .show_ui(&mut sub, |ui| {
            for (index, opt) in opts.iter().enumerate() {
                if ui.selectable_label(index == p.ix(i), *opt).clicked() {
                    p.put(i, index as f32)
                }
            }
        })
        .response
        .on_hover_text(PARAMS[i].name);
}
pub(super) fn readout(ui: &mut Ui, p: &mut Patch, i: usize, x: f32, y: f32, w: f32) {
    let par = &PARAMS[i];
    let mut sub = ui.new_child(
        UiBuilder::new()
            .id_salt(("value", i, x as i32, y as i32))
            .layout(Layout::top_down(Align::Center))
            .max_rect(rect(ui, x - w * 0.5, y, w, 22.)),
    );
    sub.spacing_mut().interact_size = vec2(w, 20.);
    sub.spacing_mut().button_padding.x = 1.;
    sub.style_mut().override_font_id = Some(FontId::monospace(10.9));
    sub.visuals_mut().widgets.inactive.weak_bg_fill = C::from_black_alpha(52);
    sub.visuals_mut().widgets.inactive.bg_fill = BLACK;
    sub.visuals_mut().override_text_color = Some(C::from_rgb(215, 218, 234));
    let mut val = p.v(i);
    let digits = if par.discrete || par.unit == " Hz" && par.max > 500. || par.max >= 500. {
        0
    } else {
        1
    };
    let res = sub.add(
        DragValue::new(&mut val)
            .range(par.min..=par.max)
            .speed((par.max - par.min) / 400.)
            .fixed_decimals(digits)
            .suffix(par.unit),
    );
    if res.changed() && val.is_finite() {
        p.put(i, if par.discrete { val.round() } else { val })
    }
    res.on_hover_text(format!("{} · Click to type", par.name));
}
pub(super) fn lamp(g: &Painter, c: Pos2, active: bool, colour: C) {
    g.circle(c, 4.4, BLACK, Stroke::new(1f32, C::from_white_alpha(44)));
    if active {
        g.circle_filled(c, 7., colour.gamma_multiply(0.11));
        g.circle_filled(c, 3.1, colour);
        g.circle_filled(c - vec2(0.5, 0.7), 1.45, C::WHITE);
    } else {
        g.circle_filled(c, 2.7, C::from_gray(58));
    }
}
fn enamel(ctx: &Context) -> TextureHandle {
    let key = Id::new("forge-knurl");
    if let Some(h) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return h;
    }
    const W: usize = 144;
    let mut pixels = Vec::with_capacity(W * W);
    for y in 0..W {
        for x in 0..W {
            let v =
                (vec2(x as f32, y as f32) + Vec2::splat(0.5)) / (W as f32 / 2.) - Vec2::splat(1.);
            let r = v.length();
            if r >= 1. {
                pixels.push(C::TRANSPARENT);
                continue;
            }
            let light = ((-0.35 * v.x - 0.91 * v.y) / r).clamp(-1., 1.);
            let angle = v.y.atan2(v.x);
            let brushed = (angle * 2. + 0.6).cos().abs().powi(5);
            let ridges = (angle * 48.).cos();
            let grey = if r > 0.963 {
                42. + light * 30.
            } else if r > 0.817 {
                32. + light * 17. + ridges * 10.
            } else if r > 0.786 {
                87. + light * 48.
            } else if r > 0.748 {
                26. + light * 15.
            } else if r > 0.712 {
                123. + light * 90.
            } else {
                45. + brushed * 14. + light * 5. - v.y * 9. + (r * 130.).sin() * 1.3
            };
            let g = grey as u8;
            pixels.push(C::from_rgb(g, g.saturating_add(1), g.saturating_add(3)));
        }
    }
    let h = ctx.load_texture(
        "forge-dial",
        ColorImage::new([W, W], pixels),
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(key, h.clone()));
    h
}
pub(super) fn rotary(ui: &mut Ui, p: &mut Patch, i: usize, x: f32, y: f32, d: f32, accent: C) {
    let c = ui.max_rect().min + vec2(x, y);
    let r = Rect::from_center_size(c, Vec2::splat(d));
    let res = ui
        .interact(
            r.expand(2.),
            ui.id().with(("knob", i, x as i32, y as i32)),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::ResizeVertical);
    if res.dragged() {
        let delta = ui.input(|i| i.pointer.delta());
        let k = if ui.input(|i| i.modifiers.shift) {
            0.0009
        } else {
            0.006
        };
        p.0[i] = (p.0[i] + (delta.x - delta.y) * k).clamp(0., 1.)
    }
    if res.double_clicked() {
        p.0[i] = factory()[p.ix(0)].patch.0[i]
    }
    if res.has_focus() {
        let delta =
            ui.input(|i| i.key_pressed(Key::ArrowUp) as i32 - i.key_pressed(Key::ArrowDown) as i32);
        if delta != 0 {
            p.0[i] = (p.0[i] + delta as f32 * 0.01).clamp(0., 1.)
        }
    }
    let g = ui.painter();
    let a = d * 0.5;
    let v = p.0[i];
    let dir = |t: f32| Vec2::angled(2.26 + 4.91 * t);
    g.circle_filled(c + vec2(0., 2.2), a + 1., C::from_black_alpha(130));
    g.circle_filled(c, a + 0.6, C::from_gray(10));
    g.image(
        enamel(ui.ctx()).id(),
        r,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        C::WHITE,
    );
    let active = if res.hovered() || res.dragged() || res.has_focus() {
        C::WHITE
    } else {
        accent
    };
    if d > 36. {
        for n in 0..11 {
            let along = dir(n as f32 / 10.);
            let colour = if n as f32 <= v * 10. {
                active
            } else {
                C::from_white_alpha(85)
            };
            g.line_segment(
                [
                    c + along * (a + 2.7),
                    c + along * (a + if n % 5 == 0 { 6. } else { 4.6 }),
                ],
                Stroke::new(1.2f32, colour),
            );
        }
    }
    g.line_segment(
        [c + dir(v) * a * 0.35, c + dir(v) * a * 0.91],
        Stroke::new((d / 19.).clamp(1.65, 3.), active),
    );
    res.on_hover_text(format!(
        "{}  {}\nDrag to adjust · Shift for fine control\nDouble-click to reset",
        PARAMS[i].name,
        PARAMS[i].display(v)
    ));
}
pub(super) fn dial(
    ui: &mut Ui,
    p: &mut Patch,
    i: usize,
    x: f32,
    y: f32,
    d: f32,
    label: &str,
    colour: C,
) {
    center(ui, x, y + 8., label, 12.2, TEXT);
    rotary(ui, p, i, x, y + 23. + d * 0.5, d, colour);
    let wide = matches!(i, 81 | 82 | 90 | BLOOM);
    readout(ui, p, i, x, y + 28. + d, if wide { 71. } else { 64. });
}
pub(super) fn dials(
    ui: &mut Ui,
    p: &mut Patch,
    ids: &[usize],
    x: f32,
    y: f32,
    w: f32,
    d: f32,
    colour: C,
) {
    for (j, &i) in ids.iter().enumerate() {
        dial(
            ui,
            p,
            i,
            x + (j as f32 + 0.5) * w / ids.len() as f32,
            y,
            d,
            PARAMS[i].name,
            colour,
        );
    }
}
