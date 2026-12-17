use super::*;
use std::f32::consts::PI;

fn tick(ui: &Ui, c: Pos2, color: C) {
    ui.painter().add(Shape::line(
        vec![c + v(-4., 0.), c + v(-1.2, 3.), c + v(4., -3.4)],
        Stroke::new(1.5_f32, color),
    ));
}
fn arc(ui: &Ui, c: Pos2, r: f32, start: f32, end: f32, width: f32, color: C) {
    // A zero-length arc must not be tessellated. Coincident points produce
    // non-finite joins on small attack values in some tessellators.
    let length = (end - start) * r;
    if length < 0.6 {
        return;
    }
    let steps = (length / 2.5).ceil().max(1.) as usize;
    let path = (0..=steps)
        .map(|i| {
            let a = start + (end - start) * i as f32 / steps as f32;
            c + v(a.cos(), a.sin()) * r
        })
        .collect();
    ui.painter()
        .add(Shape::line(path, Stroke::new(width, color)));
}

impl Panel {
    pub(super) fn value(&mut self, ui: &mut Ui, p: &mut Patch, id: P, r: Rect) {
        let raw = id as usize;
        let spec = PARAMS[raw];
        if self.editing == Some(id) {
            outline(ui, r, 4, PAPER, BRASS);
            let field = ui.put(
                r.shrink2(v(5., 1.)),
                e::TextEdit::singleline(&mut self.entry)
                    .id(Id::new(("entry", raw)))
                    .font(font(13.))
                    .char_limit(16)
                    .margin(e::Margin::symmetric(0, 2))
                    .frame(false),
            );
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.editing = None;
                field.surrender_focus();
            } else if field.lost_focus() || ui.input(|i| i.key_pressed(Key::Enter)) {
                if let Some(n) = spec.parse(&self.entry) {
                    p.apply(raw, n);
                }
                self.editing = None;
                field.surrender_focus();
            } else {
                field.request_focus();
            }
        } else {
            let b = interact(ui, ("value", raw), r).on_hover_cursor(e::CursorIcon::Text);
            if b.hovered() {
                ui.painter().rect_filled(r, 4, HOVER);
            }
            let label = spec.display(p.unit(id));
            text(
                ui,
                pt(r.left() + 4., r.center().y),
                LEFT,
                &label,
                13.,
                BROWN,
            );
            if b.clicked() {
                self.editing = Some(id);
                self.entry = String::new();
            }
        }
    }

    pub(super) fn output(&mut self, ui: &mut Ui, p: &mut Patch) {
        let id = P::Output;
        text(ui, pt(668., 31.), LEFT, "Output", 14., INK);
        let area = rect(731., 17., 137., 29.);
        let b = ui
            .interact(area, Id::new("level"), Sense::click_and_drag())
            .on_hover_cursor(e::CursorIcon::ResizeHorizontal);
        if let Some(point) = b.interact_pointer_pos() {
            p.apply(id as usize, (point.x - area.left()) / area.width());
        }
        if b.double_clicked() {
            p.set(id, Patch::from_program(p.program()).plain(id));
        }
        let x = area.left() + p.unit(id) * area.width();
        ui.painter()
            .rect_filled(rect(area.left(), 30., area.width(), 3.), 2, LINE);
        ui.painter()
            .rect_filled(rect(area.left(), 30., x - area.left(), 3.), 2, BRASS);
        ui.painter().circle(
            pt(x, 31.5),
            if b.hovered() { 6.5 } else { 5.5 },
            PAPER,
            Stroke::new(2f32, GOLD),
        );
        self.value(ui, p, id, rect(887., 19., 70., 25.));
        stroke(ui, pt(968., 20.), pt(968., 43.), 1., LINE);
    }

    pub(super) fn articulations(&mut self, ui: &mut Ui, p: &mut Patch) {
        let index = p.program();
        let selector = match index {
            32..112 => Some(P::StringArt),
            112..219 => Some(P::WindArt),
            219..299 => Some(P::A),
            299..408 => Some(P::PercussionArt),
            _ => None,
        };
        if let Some(id) = selector {
            let choices = PARAMS[id as usize].choices;
            let width = choices
                .iter()
                .map(|s| {
                    ui.painter()
                        .layout_no_wrap((*s).into(), font(13.), INK)
                        .size()
                        .x
                })
                .sum::<f32>();
            let pad = ((615. - width) / choices.len() as f32).clamp(9., 34.);
            let mut x = 310.;
            for (i, s) in choices.iter().enumerate() {
                let w = ui
                    .painter()
                    .layout_no_wrap((*s).into(), font(13.), INK)
                    .size()
                    .x
                    + pad;
                let r = rect(x, 368., w, 31.);
                let b = interact(ui, ("art", i), r);
                let selected = p.plain(id) as usize == i;
                if selected || b.hovered() {
                    ui.painter()
                        .rect_filled(r, 6, if selected { INK } else { HOVER });
                }
                text(
                    ui,
                    r.center(),
                    MID,
                    s,
                    13.,
                    if selected { PAPER } else { STEEL },
                );
                if b.clicked() {
                    p.set(id, i as f32);
                }
                x += w + 2.;
            }
        } else if index < SCORES.len() {
            let mut x = 310.;
            for (part, &id) in SCORES[index].parts.iter().zip(PARTS.iter()) {
                let label = match part.desk {
                    Desk::Strings => "Strings",
                    Desk::Winds => {
                        if part.program == 75 {
                            "Trumpet"
                        } else {
                            "Woodwinds"
                        }
                    }
                    Desk::Voices => {
                        if matches!(part.program, 11 | 21) {
                            "Solo voice"
                        } else {
                            "Choir"
                        }
                    }
                    Desk::Brass => "Brass",
                    Desk::Percussion => {
                        if matches!(part.program, 1 | 15..=23) {
                            "Timpani"
                        } else {
                            "Percussion"
                        }
                    }
                    Desk::Gallery => match part.program {
                        0 | 1 | 15..=17 => "Harp",
                        2 | 18 | 19 => "Harpsichord",
                        10..=12 | 20 => "Organ",
                        13 | 14 => "Double bass",
                        _ => "Mallets",
                    },
                };
                let w = ui
                    .painter()
                    .layout_no_wrap(label.into(), font(13.), INK)
                    .size()
                    .x
                    + 40.;
                let r = rect(x, 368., w, 31.);
                let b = interact(ui, ("desk", id as usize), r);
                let selected = p.unit(id) >= 0.5;
                outline(
                    ui,
                    r,
                    6,
                    if b.hovered() {
                        SAND
                    } else if selected {
                        IVORY
                    } else {
                        PAPER
                    },
                    if selected {
                        C::from_rgb(213, 205, 186)
                    } else {
                        LINE
                    },
                );
                let center = pt(x + 16., 383.5);
                if selected {
                    tick(ui, center, GOLD);
                } else {
                    ui.painter()
                        .circle_stroke(center, 4., Stroke::new(1f32, MUTED));
                }
                text(
                    ui,
                    pt(x + 28., 383.5),
                    LEFT,
                    label,
                    13.,
                    if selected { INK } else { MUTED },
                );
                if b.clicked() {
                    p.set(id, if selected { 0. } else { 1. });
                }
                x += w + 8.;
            }
        } else {
            let group: &[usize] = match index - GALLERY_START {
                0 | 1 | 15..=17 => &[0, 1, 15, 16, 17],
                2 | 18 | 19 => &[2, 18, 19],
                3 | 21 | 22 => &[3, 21, 22],
                4 | 5 => &[4, 5],
                6 | 7 => &[6, 7],
                8 | 9 => &[8, 9],
                10..=12 | 20 => &[10, 11, 12, 20],
                _ => &[13, 14, 23],
            };
            let mut x = 310.;
            for &i in group {
                let selected = index == GALLERY_START + i;
                let s = match i {
                    0 => "Concert",
                    1 => "Folk",
                    2 => "Single",
                    4 => "Glockenspiel",
                    5 => "Tubular bells",
                    6 | 8 => "Soft mallets",
                    7 | 9 => "Hard mallets",
                    10 => "Chapel",
                    11 => "Grand",
                    12 => "Plenum",
                    13 => "Arco",
                    14 => "Pizzicato",
                    15 => "Duet",
                    16 => "Silver",
                    17 => "Chimes",
                    18 => "Octave",
                    19 => "Continuo",
                    20 => "Bells",
                    23 => "Marimba",
                    _ => gallery::PROGRAMS[i].name,
                };
                let w = ui
                    .painter()
                    .layout_no_wrap(s.into(), font(13.), INK)
                    .size()
                    .x
                    + 31.;
                let r = rect(x, 368., w, 31.);
                let b = interact(ui, ("gallery", i), r);
                if selected || b.hovered() {
                    ui.painter()
                        .rect_filled(r, 6, if selected { INK } else { HOVER });
                }
                text(
                    ui,
                    r.center(),
                    MID,
                    s,
                    13.,
                    if selected { PAPER } else { STEEL },
                );
                if b.clicked() {
                    p.apply(0, PARAMS[0].normalized((GALLERY_START + i) as f32));
                }
                x += w + 3.;
            }
        }
        let detail = rect(951., 368., 102., 31.);
        let b = interact(ui, "settings", detail);
        let color = if self.settings { BROWN } else { STEEL };
        if b.hovered() || self.settings {
            ui.painter()
                .rect_filled(detail, 6, if self.settings { SAND } else { HOVER });
        }
        for (i, offset) in [9., 4., 11.].iter().enumerate() {
            let y = 378.5 + i as f32 * 5.;
            stroke(ui, pt(964., y), pt(979., y), 1., color);
            ui.painter()
                .circle(pt(964. + offset, y), 1.75, PAPER, Stroke::new(1f32, color));
        }
        text(
            ui,
            pt(989., 383.),
            LEFT,
            if self.settings { "Back" } else { "Details" },
            13.,
            color,
        );
        if b.clicked() {
            self.settings = !self.settings;
            self.disconnect_pointer();
            self.editing = None;
            self.drag = None;
        }
        stroke(ui, pt(310., 418.), pt(1052., 418.), 1., LINE);
    }
    pub(super) fn macros(&mut self, ui: &mut Ui, p: &mut Patch) {
        let program = p.program();
        let performance = match program {
            219..299 => (P::Morph, "Vowel mix"),
            299..408 => (P::Dynamics, "Velocity"),
            112..219 => (P::Dynamics, "Breath"),
            _ => (P::Dynamics, "Dynamics"),
        };
        let attack = if (219..299).contains(&program) {
            P::VoiceAttack
        } else {
            P::Attack
        };
        let ids = [
            performance,
            (attack, "Attack"),
            (P::Release, "Release"),
            (P::Room, "Hall"),
        ];
        for (i, (id, label)) in ids.into_iter().enumerate() {
            let x = 316. + i as f32 * 190.;
            if i > 0 {
                stroke(ui, pt(x - 22., 449.), pt(x - 22., 495.), 1., LINE);
            }
            let center = pt(x + 33., 472.);
            let r = Rect::from_center_size(center, v(67., 69.));
            let b = ui
                .interact(r, Id::new(("knob", id as usize)), Sense::click_and_drag())
                .on_hover_cursor(e::CursorIcon::ResizeVertical);
            if b.drag_started() {
                self.drag = Some((id, p.unit(id)));
            }
            if b.dragged()
                && let Some((drag, origin)) = self.drag
                && drag == id
            {
                let scale = if ui.input(|i| i.modifiers.shift) {
                    950.
                } else {
                    165.
                };
                let d = ui.input(|i| {
                    i.pointer
                        .press_origin()
                        .zip(i.pointer.interact_pos())
                        .map(|(a, b)| b - a)
                        .unwrap_or_default()
                });
                p.apply(id as usize, origin + (d.x - d.y) / scale);
            }
            if b.drag_stopped() {
                self.drag = None;
            }
            if b.double_clicked() {
                p.apply(id as usize, Patch::from_program(program).unit(id));
            }
            if b.hovered() {
                let delta = ui.input(|i| i.raw_scroll_delta.y);
                if delta != 0. {
                    p.apply(id as usize, p.unit(id) + delta.signum() * 0.01);
                }
            }
            let start = PI * 0.75;
            let end = start + PI * 1.5;
            let angle = start + (end - start) * p.unit(id);
            arc(ui, center, 29., start, end, 2.55, LINE);
            arc(
                ui,
                center,
                29.,
                start,
                angle,
                2.55,
                if b.hovered() { GOLD } else { BRASS },
            );
            for (rad, offset, alpha) in [(25., 2.4, 9), (24., 1.6, 19), (23., 1.1, 23)] {
                ui.painter()
                    .circle_filled(center + v(0., offset), rad, C::from_black_alpha(alpha));
            }
            ui.painter().circle(
                center,
                23.,
                PAPER,
                Stroke::new(1f32, C::from_rgb(207, 201, 187)),
            );
            ui.painter().circle(
                center,
                20.5,
                IVORY,
                Stroke::new(1f32, C::from_rgb(242, 239, 231)),
            );
            let n = v(angle.cos(), angle.sin());
            stroke(ui, center + n * 11., center + n * 19., 2.1, INK);
            text(ui, pt(x + 79., 458.), LEFT, label, 14., INK);
            self.value(ui, p, id, rect(x + 75., 469., 82., 25.));
        }
        stroke(ui, pt(310., 524.), pt(1052., 524.), 1., LINE);
    }
}
