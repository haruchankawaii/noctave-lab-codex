use super::*;

impl Panel {
    pub(super) fn options(&mut self, ui: &mut Ui, p: &mut Patch) {
        use P::*;
        let n = p.program();
        let tabs = ["Performance", "Tone & setup"];
        for (i, label) in tabs.iter().enumerate() {
            let r = rect(310. + i as f32 * 138., 430., 132., 29.);
            let b = interact(ui, ("detail", i), r);
            let selected = self.space == (i == 1);
            if selected || b.hovered() {
                ui.painter()
                    .rect_filled(r, 5, if selected { SAND } else { IVORY });
            }
            text(
                ui,
                r.center(),
                MID,
                label,
                13.,
                if selected { BROWN } else { STEEL },
            );
            if b.clicked() {
                self.space = i == 1;
                self.editing = None;
            }
        }
        let ids: &[P] = if self.space {
            if (299..408).contains(&n) {
                &[Tone, Width, Room, Decay, Echo, Time, Damping, BendRange]
            } else {
                &[Tone, Width, Room, Decay, Echo, Time, BendRange]
            }
        } else {
            match n {
                32..112 => &[
                    Section, StringMode, Dynamics, Vibrato, Attack, Hold, Release, Legato,
                ],
                112..219 => &[
                    InstrumentA,
                    InstrumentB,
                    Blend,
                    Interval,
                    WindMode,
                    Range,
                    Dynamics,
                    Vibrato,
                    Attack,
                    Hold,
                    Release,
                    Legato,
                ],
                219..299 => &[
                    Group,
                    VoiceMode,
                    B,
                    Morph,
                    VoiceAttack,
                    Hold,
                    Release,
                    VoiceTransition,
                    VoiceVibrato,
                ],
                299..408 => &[
                    Layout, SoundA, SoundB, Blend, Tail, Tune, Dynamics, Interval, Attack, Release,
                    Rate, Rise,
                ],
                _ => &[Dynamics, Attack, Hold, Release],
            }
        };
        debug_assert!(ids.len() <= 12);
        for (i, &id) in ids.iter().take(12).enumerate() {
            let raw = id as usize;
            let spec = PARAMS[raw];
            let x = 310. + (i % 4) as f32 * 191.;
            let y = 467. + (i / 4) as f32 * 61.;
            let name = spec.name;
            if spec.choices.is_empty() {
                text(ui, pt(x, y + 12.), LEFT, name, 12., STEEL);
                self.value(ui, p, id, rect(x + 97., y, 77., 24.));
                let bar = rect(x, y + 26., 167., 18.);
                let b = ui
                    .interact(bar, Id::new(("fine", raw)), Sense::click_and_drag())
                    .on_hover_cursor(e::CursorIcon::ResizeHorizontal);
                if let Some(pos) = b.interact_pointer_pos() {
                    p.apply(raw, (pos.x - x) / bar.width());
                }
                if b.double_clicked() {
                    p.apply(raw, Patch::from_program(n).unit(id));
                }
                let value = p.unit(id) * bar.width();
                ui.painter()
                    .rect_filled(rect(x, y + 34., 167., 3.), 2, LINE);
                ui.painter()
                    .rect_filled(rect(x, y + 34., value, 3.), 2, BRASS);
                ui.painter().circle(
                    pt(x + value, y + 35.5),
                    4.5,
                    PAPER,
                    Stroke::new(1.5_f32, GOLD),
                );
            } else {
                text(ui, pt(x, y + 9.), LEFT, name, 12., STEEL);
                let r = rect(x, y + 20., 170., 28.);
                ui.scope_builder(e::UiBuilder::new().max_rect(r), |ui| {
                    ui.spacing_mut().interact_size.y = 27.;
                    ui.style_mut().visuals.widgets.inactive.weak_bg_fill = IVORY;
                    ui.style_mut().visuals.widgets.inactive.bg_stroke = Stroke::new(1f32, LINE);
                    let mut which = p.plain(id) as usize;
                    e::ComboBox::from_id_salt(("select", raw))
                        .width(168.)
                        .height(250.)
                        .show_index(ui, &mut which, spec.choices.len(), |i| {
                            spec.choices[i].to_owned()
                        });
                    if which != p.plain(id) as usize {
                        p.set(id, which as f32);
                    }
                });
            }
        }
    }
}
