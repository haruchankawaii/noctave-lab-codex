use super::colors;
use crate::{
    effects::{EqBand, EqFilter},
    routing::MixerNode,
    spectrum::*,
};
use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke, Ui, Vec2};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

struct Input {
    tap: Arc<Tap>,
    pos: u64,
}
impl Input {
    fn connect(id: Uuid, track: bool) -> Self {
        let tap = tap(id, track);
        let pos = tap.request();
        Self { tap, pos }
    }
}
struct Pass {
    focus: Input,
    rest: Vec<Input>,
    stats: Balance,
    started: f64,
    frames: u64,
    before: [EqBand; 8],
}
struct Panel {
    input: Input,
    fft: Analyzer,
    last: f64,
    live: Reading,
    freeze: bool,
    hold: Vec<f32>,
    reference: Option<Power>,
    strength: f32,
    boost: bool,
    target: Option<Uuid>,
    pass: Option<Pass>,
    message: String,
    expanded: bool,
    selected: Option<usize>,
}
impl Panel {
    fn new(id: Uuid) -> Self {
        Self {
            input: Input::connect(id, false),
            fft: Analyzer::default(),
            last: -1.,
            live: Reading::default(),
            freeze: false,
            hold: vec![],
            reference: None,
            strength: 0.8,
            boost: true,
            target: None,
            pass: None,
            message: String::new(),
            expanded: false,
            selected: None,
        }
    }
    fn tick(&mut self, now: f64, bands: &mut [EqBand; 8], enabled: bool) -> bool {
        if !enabled {
            self.pass = None;
            self.message = "Enable the insert to analyse audio.".into();
            return false;
        }
        if now - self.last < 0.064 {
            return false;
        }
        self.last = now;
        if !self.freeze
            && let Some(mut fresh) = self.fft.measure(&self.input.tap, &mut self.input.pos, true)
        {
            if fresh.rate == self.live.rate {
                for (v, last) in fresh.trace.iter_mut().zip(&self.live.trace) {
                    *v = (*v).max(*last * 0.58)
                }
            }
            if self.hold.len() != fresh.trace.len() {
                self.hold = fresh.trace.clone()
            }
            for (h, v) in self.hold.iter_mut().zip(&fresh.trace) {
                *h = (*h).max(*v)
            }
            self.live = fresh;
        }
        let Some(pass) = &mut self.pass else {
            return false;
        };
        if pass.before != *bands || now - pass.started > 10. {
            self.message = if pass.before != *bands {
                "Cancelled · EQ changed"
            } else {
                "Play the track with another audible instrument and retry."
            }
            .into();
            self.pass = None;
            return false;
        }
        let start = pass.focus.pos;
        let Some(main) = self
            .fft
            .measure(&pass.focus.tap, &mut pass.focus.pos, false)
        else {
            return false;
        };
        let mut other = [0.; BINS];
        for i in &mut pass.rest {
            if let Some(b) = self.fft.measure(&i.tap, &mut i.pos, false)
                && b.rate == main.rate
            {
                for (v, p) in other.iter_mut().zip(b.levels) {
                    *v += p
                }
            }
        }
        if pass.stats.push(&main, &other) {
            pass.frames += (pass.focus.pos - start).min(8192)
        }
        if pass.frames < 2 * main.rate as u64 || pass.stats.count < 8 {
            return false;
        }
        let changes = pass.stats.suggest(self.strength, self.boost);
        self.pass = None;
        if changes.is_empty() {
            self.message = "No strong simultaneous masking detected.".into();
            return false;
        }
        let mut next = [EqBand {
            enabled: false,
            filter: EqFilter::Bell,
            frequency_hz: 1000.,
            q: 1.,
            gain_db: 0.,
        }; 8];
        next[..changes.len()].copy_from_slice(&changes);
        self.message = format!(
            "{} adjustments · listen in context and compare bypass.",
            changes.len()
        );
        self.selected = Some(0);
        let changed = next != *bands;
        *bands = next;
        changed
    }
    fn start(&mut self, now: f64, node: MixerNode, tracks: &[(Uuid, String)], bands: [EqBand; 8]) {
        let MixerNode::Track(id) = node else {
            self.message = "Auto Correct is available on individual tracks.".into();
            return;
        };
        let rest: Vec<_> = tracks
            .iter()
            .filter(|(n, _)| *n != id && self.target.is_none_or(|t| t == *n))
            .map(|(n, _)| Input::connect(*n, true))
            .collect();
        if rest.is_empty() {
            self.message = "Choose a second track for comparison.".into();
            return;
        }
        self.freeze = false;
        self.message.clear();
        self.pass = Some(Pass {
            focus: Input::connect(id, true),
            rest,
            started: now,
            stats: Default::default(),
            frames: 0,
            before: bands,
        });
    }
    fn graph(&mut self, ui: &mut Ui, h: f32, bands: &[EqBand; 8]) {
        let (r, res) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), h), egui::Sense::hover());
        let c = colors();
        let p = ui.painter_at(r);
        p.rect_filled(r, 6., c.side);
        let a = Rect::from_min_max(r.min + Vec2::new(7., 10.), r.max - Vec2::new(9., 22.));
        let x = |f: f32| a.left() + a.width() * (f / 20.).log10() / 3.;
        let y = |v: f32| a.bottom() - a.height() * ((v + 84.) / 84.).clamp(0., 1.);
        let font = FontId::monospace(10.);
        for hz in [50., 100., 200., 500., 1000., 2000., 5000., 10000.] {
            if a.width() < 480. && matches!(hz, 50. | 200. | 2000. | 5000.) {
                continue;
            }
            p.vline(x(hz), a.y_range(), Stroke::new(1.0_f32, c.line));
            let name = if hz >= 1000. {
                format!("{}k", hz / 1000.)
            } else {
                format!("{hz}")
            };
            p.text(
                Pos2::new(x(hz), a.bottom() + 5.),
                Align2::CENTER_TOP,
                name,
                font.clone(),
                c.muted,
            );
        }
        for level in [-12., -36., -60.] {
            p.hline(a.x_range(), y(level), Stroke::new(1.0_f32, c.line));
            p.text(
                Pos2::new(a.left(), y(level)),
                Align2::LEFT_BOTTOM,
                level.to_string(),
                font.clone(),
                c.muted,
            );
        }
        let curve = |values: &[f32], ink: Color32, width: f32, offset: f32| {
            if values.len() < 2 {
                return;
            }
            let points = values
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let xx = a.left() + a.width() * (i as f32 + 0.5) / values.len() as f32;
                    Pos2::new(xx, y(db(*v) + offset))
                })
                .collect();
            p.add(egui::Shape::line(points, Stroke::new(width, ink)));
        };
        if self.live.trace.is_empty() {
            p.text(
                a.center(),
                Align2::CENTER_CENTER,
                "Play audio to see the spectrum",
                FontId::proportional(12.),
                c.secondary,
            );
        } else {
            // At the bass end some display cells have no FFT bin. Interpolate
            // only physically empty cells, never a measured notch.
            let connect = |v: &[f32]| {
                let mut points = vec![];
                let mut prev = 0;
                for (i, &val) in v.iter().enumerate() {
                    let end = (20. * 2f32.powf((i + 1) as f32 / 18.) * 8192.
                        / self.live.rate as f32)
                        .ceil() as usize;
                    if end > prev {
                        points.push(Pos2::new(
                            a.left() + a.width() * (i as f32 + 0.5) / 180.,
                            y(db(val)),
                        ));
                    }
                    prev = end;
                }
                points
            };
            if !self.hold.is_empty() {
                p.add(egui::Shape::line(
                    connect(&self.hold),
                    Stroke::new(1.0_f32, c.muted),
                ));
            }
            let pts = connect(&self.live.trace);
            for pair in pts.windows(2) {
                p.add(egui::Shape::convex_polygon(
                    vec![
                        pair[0],
                        pair[1],
                        Pos2::new(pair[1].x, a.bottom()),
                        Pos2::new(pair[0].x, a.bottom()),
                    ],
                    c.accent.gamma_multiply(0.14),
                    Stroke::NONE,
                ));
            }
            p.add(egui::Shape::line(pts, Stroke::new(1.8_f32, c.accent)));
            if let Some(reference) = &self.reference {
                curve(
                    reference,
                    Color32::from_rgb(232, 169, 88),
                    1.6,
                    db(sum(&self.live.levels)) - db(sum(reference)),
                );
            }
        }
        for b in bands.iter().filter(|b| b.enabled && b.gain_db.abs() > 0.01) {
            let xx = x(b.frequency_hz);
            let color = if b.gain_db < 0. { c.danger } else { c.accent };
            p.vline(xx, a.y_range(), Stroke::new(1.0_f32, color));
            p.circle_filled(Pos2::new(xx, a.top() + 3.), 3., color);
        }
        if let Some(pos) = res.hover_pos().filter(|v| a.contains(*v)) {
            let t = (pos.x - a.left()) / a.width();
            let freq = 20. * 1000f32.powf(t);
            let i = ((t * 30.) as usize).min(29);
            p.vline(pos.x, a.y_range(), Stroke::new(1.0_f32, c.text));
            res.on_hover_text(format!(
                "{freq:.0} Hz   ·   {:.1} dBFS RMS in band",
                db(self.live.levels[i])
            ));
        }
    }
}

impl Panel {
    fn tools(
        &mut self,
        ui: &mut Ui,
        now: f64,
        node: MixerNode,
        tracks: &[(Uuid, String)],
        bands: &mut [EqBand; 8],
        enabled: bool,
    ) -> bool {
        let mut changed = false;
        let c = colors();
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(self.freeze, "Freeze").clicked() {
                self.freeze = !self.freeze
            }
            if ui.button("Clear peak").clicked() {
                self.hold.clear()
            }
            let has_audio = sum(&self.live.levels) > 1e-8;
            if ui
                .add_enabled(has_audio, egui::Button::new("Capture reference"))
                .clicked()
            {
                self.reference = Some(self.live.levels)
            }
            if self.reference.is_some() && ui.button("Clear ref").clicked() {
                self.reference = None;
            }
        });
        if let Some(r) = &self.reference {
            let a = &self.live.levels;
            let mut delta: Vec<_> = (0..BINS)
                .filter(|&i| a[i] > sum(a) * 0.001 && r[i] > sum(r) * 0.001)
                .map(|i| (i, db(a[i]) - db(sum(a)) - db(r[i]) + db(sum(r))))
                .collect();
            delta.sort_by(|a, b| a.1.total_cmp(&b.1));
            if let (Some(&(i, lo)), Some(&(j, hi))) = (delta.first(), delta.last()) {
                ui.label(format!("Relative to reference    {:.0} Hz  {lo:+.1} dB     ·     {:.0} Hz  {hi:+.1} dB",hz(i),hz(j)));
            }
        }
        ui.separator();
        if let MixerNode::Track(id) = node {
            if self
                .target
                .is_some_and(|t| t == id || !tracks.iter().any(|(v, _)| *v == t))
            {
                self.target = None;
                self.pass = None
            }
            let running = self.pass.is_some();
            ui.add_enabled_ui(!running, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Compare");
                    let label = tracks
                        .iter()
                        .find(|(t, _)| Some(*t) == self.target)
                        .map_or("Other tracks", |(_, n)| n.as_str());
                    egui::ComboBox::from_id_salt("compare")
                        .width(145.)
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.target, None, "Other tracks");
                            for (t, n) in tracks {
                                if *t != id {
                                    ui.selectable_value(&mut self.target, Some(*t), n);
                                }
                            }
                        });
                    ui.add(
                        egui::Slider::new(&mut self.strength, 0.1..=1.)
                            .step_by(0.05)
                            .text("Strength"),
                    );
                    ui.checkbox(&mut self.boost, "Allow gentle boost");
                })
            });
            ui.horizontal_wrapped(|ui|{
            if running{
                if ui.button("Cancel").clicked(){self.pass=None}
                if let Some(pass)=&self.pass{
                    ui.label(format!("Listening   ·   {:.1} / 2 s of overlap",pass.frames as f32/pass.focus.tap.rate_hz().max(1) as f32));
                }
            }else if ui.add_enabled(enabled,egui::Button::new(egui::RichText::new("Auto Correct").strong())).on_hover_text("Play both parts. Analyse simultaneous overlap, then replace this insert’s correction bands. Undo with Ctrl+Z.").clicked(){
                self.start(now,node,tracks,*bands);
            }
            if !running && ui.button("Reset curve").clicked(){for b in &mut *bands{b.enabled=false;b.gain_db=0.}changed=true;self.message.clear();}
        });
        } else {
            ui.label("Use a track insert to compare instruments with Auto Correct.");
        }
        if !self.message.is_empty() {
            ui.colored_label(c.secondary, &self.message);
        } else if self.pass.is_none() {
            ui.colored_label(
                c.secondary,
                "Play both parts. Auto Correct replaces only this insert’s curve.",
            );
        }
        ui.horizontal_wrapped(|ui| {
            for (j, b) in bands.iter().enumerate() {
                if b.enabled || b.gain_db != 0. {
                    let label = format!(
                        "{:.0} Hz   {:+.1} dB{}",
                        b.frequency_hz,
                        b.gain_db,
                        if b.enabled { "" } else { " · Off" }
                    );
                    if ui
                        .selectable_label(self.selected == Some(j), label)
                        .clicked()
                    {
                        self.selected = Some(j);
                    }
                }
            }
        });
        if let Some(i) = self.selected {
            let b = &mut bands[i];
            if b.enabled || b.gain_db != 0. {
                ui.horizontal_wrapped(|ui| {
                    changed |= ui.checkbox(&mut b.enabled, "Band").changed();
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut b.frequency_hz)
                                .range(20.0..=20000.0)
                                .speed(4.)
                                .suffix(" Hz"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut b.gain_db)
                                .range(-12.0..=6.0)
                                .speed(0.1)
                                .suffix(" dB"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut b.q)
                                .range(0.25..=12.0)
                                .speed(0.05)
                                .prefix("Q "),
                        )
                        .changed();
                });
            }
        }
        changed
    }
    fn levels(&self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.small(format!("RMS  {:.1} dBFS", db(self.live.rms)));
            ui.small(format!("Peak  {:.1}", db(self.live.peak * self.live.peak)));
            ui.small(format!("L/R  {:+.2}", self.live.corr));
        });
    }
}
pub(super) fn show(
    ui: &mut Ui,
    id: Uuid,
    node: MixerNode,
    tracks: &[(Uuid, String)],
    bands: &mut [EqBand; 8],
    enabled: bool,
) -> bool {
    let key = ui.id().with(("spectrum", id));
    let data = ui.data_mut(|d| {
        d.get_temp_mut_or_insert_with(key, || Arc::new(Mutex::new(Panel::new(id))))
            .clone()
    });
    let Ok(mut s) = data.try_lock() else {
        return false;
    };
    let now = ui.input(|i| i.time);
    let mut changed = s.tick(now, bands, enabled);
    ui.push_id(id, |ui| {
        s.graph(ui, 122., bands);
        s.levels(ui);
        if ui.button("Open analyzer").clicked() {
            s.expanded = true;
        }
        if !s.expanded {
            changed |= s.tools(ui, now, node, tracks, bands, enabled)
        }
    });
    if s.expanded {
        let mut open = true;
        egui::Window::new("Spectrum Balance")
            .id(key.with("detail"))
            .open(&mut open)
            .default_size([735., 472.])
            .min_width(320.)
            .resizable(true)
            .vscroll(true)
            .show(ui.ctx(), |ui| {
                s.graph(ui, 224., bands);
                s.levels(ui);
                changed |= s.tools(ui, now, node, tracks, bands, enabled);
            });
        s.expanded = open;
    }
    if enabled && (!s.freeze || s.pass.is_some()) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(68));
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        dsp::EffectChain,
        effects::{AudioEffect, EffectKind, EffectSettings},
    };
    #[test]
    fn compare_two_active_tracks_passive_until_applied_and_undo_restores_audio() {
        let main = Uuid::new_v4();
        let key = Uuid::new_v4();
        let mut fx = AudioEffect::new(EffectKind::Spectrum);
        let mut panel = Panel::new(fx.id);
        let mut chain = EffectChain::new(48000);
        let old = fx.clone();
        chain.update(&[fx.clone()]);
        let input: Vec<_> = (0..8192)
            .map(|i| [0.22 * (std::f32::consts::TAU * i as f32 / 48.).sin(); 2])
            .collect();
        let mut data = input.clone();
        chain.process(&mut data);
        assert_eq!(input, data);
        let EffectSettings::Spectrum { bands } = &mut fx.settings else {
            unreachable!()
        };
        panel.start(
            0.,
            MixerNode::Track(main),
            &[(main, "A".into()), (key, "B".into())],
            *bands,
        );
        let mut changes = 0;
        for i in 1..=16 {
            tap(main, true).send(&data, 48000);
            tap(key, true).send(&data, 48000);
            if panel.tick(i as f64 * 0.17, bands, true) {
                changes += 1
            }
        }
        assert_eq!(changes, 1);
        assert!(bands.iter().any(|b| b.enabled && b.gain_db < 0.));
        fx.settings.validate().unwrap();
        chain.update(&[fx]);
        chain.process(&mut data);
        let energy = |x: &[[f32; 2]]| x.iter().map(|v| v[0] * v[0]).sum::<f32>();
        assert!(energy(&data) < 0.8 * energy(&input));
        chain.update(&[old]);
        let mut restored = input.clone();
        chain.process(&mut restored);
        assert_eq!(restored, input);
    }
    #[test]
    fn timeout_and_manual_edits_do_not_apply_a_stale_curve() {
        let mut panel = Panel::new(Uuid::new_v4());
        let track = MixerNode::Track(Uuid::new_v4());
        let choices = [(Uuid::new_v4(), "Ref".into())];
        let EffectSettings::Spectrum { mut bands } = EffectSettings::new(EffectKind::Spectrum)
        else {
            unreachable!()
        };
        panel.start(0., track, &choices, bands);
        assert!(!panel.tick(11., &mut bands, true));
        assert!(panel.pass.is_none());
        panel.start(12., track, &choices, bands);
        bands[0].gain_db = 2.;
        assert!(!panel.tick(13., &mut bands, true));
        assert!(panel.pass.is_none());
        assert_eq!(bands[0].gain_db, 2.);
    }
}
