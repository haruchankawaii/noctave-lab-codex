use super::*;

const BLACK: [bool; 12] = [
    false, true, false, true, false, false, true, false, true, false, true, false,
];

fn label(key: u8) -> String {
    let pitch = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ][(key % 12) as usize];
    format!("{pitch}{}", key as i16 / 12 - 1)
}

fn register(p: Patch) -> (u8, u8) {
    let n = p.program();
    let root = PREVIEW[n];
    match n {
        0..32 => {
            let desks = SCORES[n].parts;
            (
                desks.iter().map(|s| s.lo).min().unwrap() as u8,
                desks.iter().map(|s| s.hi).max().unwrap() as u8,
            )
        }
        32..112 => match p.plain(P::Section) as usize {
            0 => (28, 96),
            1 | 3 => (55, 95),
            2 | 5 | 10..=12 => (36, 73),
            4 => (48, 84),
            6 => (28, 60),
            8 => (48, 95),
            9 => (28, 67),
            _ => (root.saturating_sub(15).max(24), (root + 21).min(100)),
        },
        112..219 => (root.saturating_sub(10), (root + 13).min(108)),
        219..299 => (root.saturating_sub(11).max(31), (root + 12).min(96)),
        299..408 => {
            if root == 48 {
                (36, 60)
            } else {
                (36, 48)
            }
        }
        _ => {
            let g = &gallery::PROGRAMS[n - GALLERY_START];
            (g.low as u8, g.high as u8)
        }
    }
}

pub(super) fn key_rect(key: u8) -> Rect {
    let tone = (key % 12) as usize;
    let n = (key as usize - 12) / 12 * 7 + [0, 1, 1, 2, 2, 3, 4, 4, 5, 5, 6, 6][tone];
    let width = 742. / 57.;
    let x = 310. + (n as f32 * width).round();
    if BLACK[tone] {
        rect(x - 4., 560., 8., 50.)
    } else {
        rect(
            x,
            560.,
            ((n + 1) as f32 * width).round() - (n as f32 * width).round(),
            83.,
        )
    }
}

impl Panel {
    pub(super) fn keyboard(&mut self, ui: &mut Ui, p: &mut Patch) {
        let n = p.program();
        let switches = match n {
            32..112 => Some(P::StringArt),
            112..219 => Some(P::WindArt),
            299..408 => Some(P::PercussionArt),
            _ => None,
        };
        let (low, high) = register(*p);
        let strip = rect(310., 555., 742., 89.);
        let b = ui.interact(strip, Id::new("keyboard"), Sense::click_and_drag());
        let pos = ui.input(|i| i.pointer.hover_pos());
        let hit = pos.filter(|pos| strip.contains(*pos)).and_then(|pos| {
            [true, false].into_iter().find_map(|black| {
                (12..=108).find(|&k| BLACK[(k % 12) as usize] == black && key_rect(k).contains(pos))
            })
        });
        let linked = self.link.upgrade();
        if hit.is_some() && linked.is_some() {
            ui.ctx().set_cursor_icon(e::CursorIcon::PointingHand);
        }
        let down = b.is_pointer_button_down_on() || b.dragged();
        let next = if down { hit } else { None };
        if next != self.pressed {
            if let Some(m) = &linked {
                m.stop();
            }
            self.pressed = next;
            if let Some(k) = next {
                if k <= 18
                    && let Some(id) = switches
                {
                    p.set(id, f32::from(k - 12));
                } else if let Some(m) = &linked {
                    let r = key_rect(k);
                    let fraction = pos.map_or(0.65, |p| (p.y - r.top()) / r.height());
                    m.preview(k, (34. + 93. * fraction).round() as u8);
                }
            }
        }
        let mut readout = format!("Suggested register    {}  –  {}", label(low), label(high));
        if let Some(k) = hit {
            readout = if let Some(id) = switches
                && k <= 18
            {
                format!(
                    "{}    {}",
                    label(k),
                    PARAMS[id as usize].choices[(k - 12) as usize]
                )
            } else {
                format!("{}    MIDI {}", label(k), k)
            };
        }
        text(ui, pt(310., 542.), LEFT, &readout, 12., STEEL);
        if switches.is_some() {
            ui.painter().circle_filled(pt(762., 542.), 3., BRASS);
            text(ui, pt(772., 542.), LEFT, "Articulation", 12., MUTED);
        }
        ui.painter()
            .circle_filled(pt(898., 542.), 3., C::from_rgb(91, 120, 132));
        text(
            ui,
            pt(908., 542.),
            LEFT,
            if linked.is_some() {
                "Click to audition"
            } else {
                "MIDI input"
            },
            12.,
            MUTED,
        );
        for black in [false, true] {
            for key in 12..=108 {
                if BLACK[(key % 12) as usize] != black {
                    continue;
                }
                let r = key_rect(key);
                let pressed = self.keys[(key / 64) as usize] & (1u64 << (key % 64)) != 0
                    || self.pressed == Some(key);
                let switch = key <= 18 && switches.is_some();
                let color = if pressed {
                    BRASS
                } else if hit == Some(key) && linked.is_some() {
                    if black { GOLD } else { SAND }
                } else if switch {
                    if black {
                        C::from_rgb(140, 111, 67)
                    } else {
                        C::from_rgb(248, 237, 214)
                    }
                } else if black {
                    INK
                } else {
                    C::WHITE
                };
                let rounding = e::CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 2,
                    se: 2,
                };
                ui.painter().rect(
                    r,
                    rounding,
                    color,
                    Stroke::new(
                        1f32,
                        if black {
                            color
                        } else {
                            C::from_rgb(210, 212, 209)
                        },
                    ),
                    StrokeKind::Middle,
                );
                if !black {
                    stroke(
                        ui,
                        r.left_bottom() + v(1., -2.),
                        r.right_bottom() + v(-1., -2.),
                        2.,
                        if pressed {
                            GOLD
                        } else {
                            C::from_rgb(232, 232, 228)
                        },
                    );
                    if key % 12 == 0 {
                        text(
                            ui,
                            pt(r.center().x, 631.),
                            MID,
                            &label(key),
                            9.5,
                            if pressed { PAPER } else { MUTED },
                        );
                    }
                }
                if key >= low && key <= high {
                    ui.painter().rect_filled(
                        rect(r.left(), 554., r.width(), 2.5),
                        0,
                        C::from_rgb(91, 120, 132),
                    );
                }
                if switch {
                    ui.painter()
                        .rect_filled(rect(r.left(), 554., r.width(), 2.5), 0, BRASS);
                }
            }
        }
    }
}
