use super::*;
use P::*;
fn grid(ui: &Ui, r: Rect, n: usize, m: usize) {
    fill(ui, r, 4, WELL);
    for i in 1..n {
        let x = r.left() + r.width() * i as f32 / n as f32;
        line(
            ui,
            pt(x, r.top()),
            pt(x, r.bottom()),
            1.,
            C::from_white_alpha(9),
        );
    }
    for i in 1..m {
        let y = r.top() + r.height() * i as f32 / m as f32;
        line(
            ui,
            pt(r.left(), y),
            pt(r.right(), y),
            1.,
            C::from_white_alpha(9),
        );
    }
}
fn trace(ui: &Ui, pts: Vec<Pos2>, c: C) {
    path(ui, pts.clone(), 5., tint(c, 0.09));
    path(ui, pts, 1.85, c);
}
fn node(ui: &Ui, p: Pos2, c: C) {
    ui.painter().circle_filled(p, 4.3, WELL);
    ui.painter().circle_stroke(p, 3.25, Stroke::new(1.6_f32, c));
}
fn wave(ui: &Ui, r: Rect, p: Patch, wave: usize, pos: f32, c: C, a: bool) {
    grid(ui, r, 10, 5);
    let pivot = if a {
        0.5 + p.get(PulseWarp) * 0.0032
    } else {
        0.5
    };
    let curve = |t: f32, samples: usize| {
        let base = r.left() + 11. + t * 53.;
        let y = r.bottom() - 26. - t * (r.height() - 52.);
        (0..=samples)
            .map(|i| {
                let u = i as f32 / samples as f32;
                let value = synth::display_wave(wave, t, synth::pulse_phase(u, pivot));
                pt(base + u * (r.width() - 75.), y - value * 22.)
            })
            .collect::<Vec<_>>()
    };
    for i in (0..21).rev() {
        let t = i as f32 / 20.;
        if (pos - t).abs() > 0.031 {
            path(
                ui,
                curve(t, 124),
                1.,
                tint(c, 0.18 + (1. - (t - pos).abs()) * 0.32),
            );
        }
    }
    let line = curve(pos, 260);
    path(ui, line.clone(), 4., WELL);
    trace(ui, line, c);
    let at = pt(r.right() - 7., r.bottom() - 9. - pos * (r.height() - 18.));
    fill(ui, rect(at.x - 1.5, at.y - 5., 3., 10.), 1, c);
}
fn column(i: usize) -> f32 {
    12. + i as f32 * 355.
}
impl Panel {
    pub(super) fn synth(&mut self, ui: &mut Ui, p: &mut Patch) {
        let oscs = [
            [TableA, MorphA, LevelA, SemiA, FineA],
            [TableB, MorphB, LevelB, SemiB, FineB],
            [TableC, MorphC, LevelC, SemiC, FineC],
        ];
        for (i, [table, morph, level, semi, fine]) in oscs.into_iter().enumerate() {
            let x = column(i);
            let on = p.unit(level) > 0.;
            let c = if on { ACCENTS[i] } else { INK };
            box_at(ui, rect(x, 110., 346., 259.));
            let resp = ui.interact(
                rect(x + 9., 118., 79., 27.),
                ui.id().with(("mute", i)),
                e::Sense::click(),
            );
            let led = pt(x + 23., 131.);
            let arc = (0..=24)
                .map(|j| {
                    let a = -PI * 0.27 + 1.54 * PI * j as f32 / 24.;
                    led + v(a.cos(), a.sin()) * 6.
                })
                .collect();
            path(ui, arc, 1.7, c);
            line(ui, led - v(0., 8.), led - v(0., 0.5), 1.7, c);
            label(
                ui,
                x + 38.,
                131.,
                ["OSC A", "OSC B", "OSC C"][i],
                13.,
                if on { TEXT } else { DIM },
            );
            if resp.clicked() {
                if on {
                    self.saved[i] = p.unit(level);
                    p.set(level, 0.);
                } else {
                    p.set_normalized(level as usize, self.saved[i]);
                }
            }
            self.list(ui, p, table, rect(x + 100., 119., 190., 25.));
            let x0 = x + 306.;
            for (k, d) in [-1., 1.].into_iter().enumerate() {
                let x = x0 + k as f32 * 23.;
                let resp = ui.interact(
                    rect(x - 11., 119., 22., 25.),
                    ui.id().with(("cycle", i, k)),
                    e::Sense::click(),
                );
                arrow(ui, pt(x, 131.), d, if resp.hovered() { c } else { DIM });
                if resp.clicked() {
                    let count = PARAMS[table as usize].steps() as f32 + 1.;
                    p.set(table, (p.get(table) + d).rem_euclid(count));
                }
            }
            let graph = rect(x + 10., 152., 326., 118.);
            self.drag_value(ui, p, morph, graph, false);
            let wave_index = p.get(table) as usize + if i == 2 { synth::layer::OFFSET } else { 0 };
            wave(ui, graph, *p, wave_index, p.unit(morph), c, i == 0);
            self.row(
                ui,
                p,
                rect(x + 7., 276., 332., 88.),
                &[
                    (morph, "Position"),
                    (semi, "Semitone"),
                    (fine, "Fine"),
                    (level, "Level"),
                ],
                c,
            );
        }
        let x = column(0);
        box_at(ui, rect(x, 378., 346., 224.));
        title(ui, x + 15., 400., "Filter", MINT);
        self.list(ui, p, Filter, rect(x + 184., 387., 150., 26.));
        let r = rect(x + 11., 421., 324., 82.);
        grid(ui, r, 10, 4);
        let g = r.shrink(8.);
        let resp = ui.interact(r, ui.id().with("filter"), e::Sense::click_and_drag());
        if (resp.dragged() || resp.clicked())
            && let Some(pos) = resp.interact_pointer_pos()
        {
            p.set_normalized(Cutoff as usize, (pos.x - g.left()) / g.width());
            if resp.dragged() {
                p.set_normalized(
                    Resonance as usize,
                    p.unit(Resonance) - resp.drag_delta().y / g.height(),
                );
            }
        }
        let y = |u: f32| {
            let w = PARAMS[Cutoff as usize].plain(u) / p.get(Cutoff);
            let damping = 1.92 - 1.74 * p.unit(Resonance);
            let a = (1. - w * w).powi(2) + (damping * w).powi(2);
            let num = match p.get(Filter) as i32 {
                1 => w,
                2 => w * w,
                3 => (1. - w * w).abs(),
                _ => 1.,
            };
            let db = 20. * (num / a.sqrt()).max(0.001).log10();
            (g.top() + (17. - db) * g.height() / 52.).clamp(g.top(), g.bottom())
        };
        trace(
            ui,
            (0..=180)
                .map(|k| {
                    let u = k as f32 / 180.;
                    pt(g.left() + u * g.width(), y(u))
                })
                .collect(),
            MINT,
        );
        let pos = pt(g.left() + g.width() * p.unit(Cutoff), y(p.unit(Cutoff)));
        node(ui, pos, MINT);
        self.row(
            ui,
            p,
            rect(x + 6., 508., 334., 89.),
            &[
                (Cutoff, "Cutoff"),
                (Resonance, "Resonance"),
                (FilterDrive, "Drive"),
                (KeyTrack, "Key track"),
            ],
            MINT,
        );
        self.envelope(ui, p, column(1), 378., false);
        let x = column(2);
        box_at(ui, rect(x, 378., 346., 224.));
        title(ui, x + 15., 400., "Unison", PEACH);
        let n = p.get(Unison) as usize;
        ui.painter().text(
            pt(x + 331., 400.),
            Align2::RIGHT_CENTER,
            format!("{n} / 7"),
            e::FontId::proportional(12.),
            DIM,
        );
        let r = rect(x + 11., 421., 324., 82.);
        grid(ui, r, 8, 4);
        self.drag_value(ui, p, Detune, r, true);
        let o = r.center();
        for j in 0..n {
            let t = if n == 1 {
                0.
            } else {
                j as f32 * 2. / (n - 1) as f32 - 1.
            };
            let mid = o.x + t * (18. + p.unit(Width) * 110.);
            let h = 29. - 11. * t.abs();
            for k in -5_i32..=5 {
                let u = k as f32 / 5.;
                let spread = u * (3. + p.unit(Detune) * 16.);
                let high = h * (1. - 0.82 * u.abs());
                line(
                    ui,
                    pt(mid + spread, o.y + high),
                    pt(mid + spread, o.y - high),
                    if k == 0 { 2.2 } else { 1. },
                    tint(PEACH, 1. - 0.78 * u.abs()),
                );
            }
        }
        self.row(
            ui,
            p,
            rect(x + 6., 508., 334., 89.),
            &[
                (Unison, "Voices"),
                (Detune, "Detune"),
                (Width, "Spread"),
                (PhaseRandom, "Phase"),
            ],
            PEACH,
        );
    }
    fn envelope(&mut self, ui: &mut Ui, p: &mut Patch, x: f32, y: f32, modulation: bool) {
        let [a, d, s, r] = if modulation {
            [ModAttack, ModDecay, ModSustain, ModRelease]
        } else {
            [Attack, Decay, Sustain, Release]
        };
        box_at(ui, rect(x, y, 346., 224.));
        let c = if modulation { SKY } else { VIOLET };
        title(
            ui,
            x + 15.,
            y + 22.,
            if modulation {
                "Mod envelope"
            } else {
                "Amplitude"
            },
            c,
        );
        ui.painter().text(
            pt(x + 329., y + 22.),
            Align2::RIGHT_CENTER,
            if modulation { "MOD ENV" } else { "AMP ENV" },
            e::FontId::proportional(10.5),
            INK,
        );
        let graph = rect(x + 11., y + 43., 324., 82.);
        grid(ui, graph, 8, 4);
        let g = graph.shrink(9.);
        let top = g.top();
        let bot = g.bottom();
        let origin = g.left_bottom();
        let points = [
            origin,
            pt(g.left() + 10. + p.unit(a) * 78., top),
            pt(
                g.left() + 102. + p.unit(d) * 78.,
                bot - g.height() * p.unit(s),
            ),
            pt(g.left() + 200., bot - g.height() * p.unit(s)),
            pt(g.left() + 215. + p.unit(r) * 90., bot),
        ];
        let mut pts = vec![origin, points[1]];
        for j in [1, 3] {
            for i in 0..=50 {
                let t = i as f32 / 50.;
                let mut here = points[j].lerp(points[j + 1], t);
                here.y = points[j + 1].y + (points[j].y - points[j + 1].y) * (1. - t).powi(3);
                pts.push(here);
            }
        }
        let mut shading = e::Mesh::default();
        for (i, o) in pts.iter().enumerate() {
            let base = 2 * i as u32;
            shading.colored_vertex(*o, tint(c, 0.22));
            shading.colored_vertex(pt(o.x, bot), tint(c, 0.05));
            if i > 0 {
                shading.add_triangle(base - 2, base - 1, base);
                shading.add_triangle(base - 1, base, base + 1);
            }
        }
        ui.painter().add(shading);
        trace(ui, pts, c);
        for (j, &o) in points.iter().enumerate().skip(1) {
            node(ui, o, c);
            let response = ui.interact(
                Rect::from_center_size(o, v(17., 17.)),
                ui.id().with(("env", j, modulation)),
                e::Sense::drag(),
            );
            if response.dragged() {
                let delta = response.drag_delta();
                if j == 2 || j == 3 {
                    p.set_normalized(s as usize, p.unit(s) - delta.y / g.height());
                }
                if j != 3 {
                    let id = [a, a, d, s, r][j];
                    p.set_normalized(
                        id as usize,
                        p.unit(id) + delta.x / if j == 4 { 90. } else { 78. },
                    );
                }
            }
        }
        self.row(
            ui,
            p,
            rect(x + 6., y + 130., 334., 89.),
            &[(a, "Attack"), (d, "Decay"), (s, "Sustain"), (r, "Release")],
            c,
        );
    }

    pub(super) fn voice(&mut self, ui: &mut Ui, p: &mut Patch) {
        for (i, name) in ["Sub & noise", "Warp", "Spectral layer   /   C"]
            .iter()
            .enumerate()
        {
            let x = column(i);
            box_at(ui, rect(x, 110., 346., 259.));
            title(ui, x + 15., 132., name, ACCENTS[i]);
            let r = rect(x + 11., 156., 324., 106.);
            let g = r.shrink(10.);
            grid(ui, r, 8, 4);
            let (c, param) = match i {
                0 => {
                    self.list(ui, p, SubShape, rect(x + 184., 119., 150., 26.));
                    (VIOLET, Sub)
                }
                1 => {
                    self.list(ui, p, Warp, rect(x + 184., 119., 150., 26.));
                    (MINT, WarpAmount)
                }
                _ => {
                    self.list(ui, p, TableC, rect(x + 184., 119., 150., 26.));
                    (PEACH, ContourC)
                }
            };
            self.drag_value(ui, p, param, r, false);
            trace(
                ui,
                (0..=300)
                    .map(|j| {
                        let t = j as f32 / 300.;
                        let y = match i {
                            0 => {
                                let osc = match p.get(SubShape) as u8 {
                                    1 => 1. - ((t * 2.).fract() - 0.5).abs() * 4.,
                                    2 => {
                                        if (t * 2.).fract() < 0.5 {
                                            1.
                                        } else {
                                            -1.
                                        }
                                    }
                                    _ => (TAU * t * 2.).sin(),
                                };
                                0.5 + osc * 0.46 * p.unit(Sub)
                            }
                            1 => {
                                let b =
                                    synth::display_wave(p.get(TableB) as usize, p.unit(MorphB), t);
                                let n = p.unit(WarpAmount);
                                let phase = match p.get(Warp) as u8 {
                                    1 => t + (TAU * t).sin() * n * 0.135,
                                    2 => t + b * n * 0.20,
                                    _ => t,
                                };
                                let a = synth::display_wave(
                                    p.get(TableA) as usize,
                                    p.unit(MorphA),
                                    synth::pulse_phase(phase, 0.5 + p.get(PulseWarp) * 0.0032),
                                );
                                0.5 + 0.46
                                    * if p.get(Warp) == 3. {
                                        a * (1. - n + n * b)
                                    } else {
                                        a
                                    }
                            }
                            _ => {
                                let k = p.get(ContourC) / 100.;
                                let t = (-t * 3.).exp();
                                if k >= 0. {
                                    1. - k * t
                                } else {
                                    1. + k * (1. - t)
                                }
                            }
                        };
                        pt(g.left() + g.width() * t, g.bottom() - g.height() * y)
                    })
                    .collect(),
                c,
            );
            let params: &[(P, &str)] = match i {
                0 => &[(Sub, "Sub level"), (Noise, "Noise")],
                1 => &[(WarpAmount, "Depth"), (PulseWarp, "Pulse width")],
                _ => &[
                    (SplitC, "Split"),
                    (ContourC, "Contour"),
                    (TimeC, "Time"),
                    (Parallel, "Bypass"),
                ],
            };
            self.row(ui, p, rect(x + 6., 273., 334., 90.), params, c);
        }
        self.envelope(ui, p, column(0), 378., true);
        for (i, (name, params)) in [
            (
                "Pitch articulation",
                [
                    (Punch, "Start pitch"),
                    (PunchTime, "Return time"),
                    (PitchEnvelope, "Mod envelope"),
                ],
            ),
            (
                "Tone filter",
                [
                    (ToneCenter, "Frequency"),
                    (ToneMix, "Blend"),
                    (FilterEnvelope, "Mod envelope"),
                ],
            ),
        ]
        .iter()
        .enumerate()
        {
            let x = column(i + 1);
            let c = ACCENTS[i + 1];
            box_at(ui, rect(x, 378., 346., 224.));
            title(ui, x + 15., 400., name, c);
            if i == 1 {
                self.list(ui, p, ToneShape, rect(x + 185., 387., 149., 26.));
            }
            for (j, (id, name)) in params.iter().enumerate() {
                self.slider(
                    ui,
                    p,
                    rect(x + 16., 431. + j as f32 * 42., 314., 29.),
                    *id,
                    name,
                    c,
                );
            }
            label(
                ui,
                x + 16.,
                577.,
                if i == 0 {
                    "Pitch resets on each new note."
                } else {
                    "Modulation also affects the main filter."
                },
                11.5,
                INK,
            );
        }
    }

    pub(super) fn motion(&mut self, ui: &mut Ui, p: &mut Patch) {
        for (i, [shape, clock, rate]) in [
            [Lfo1Shape, Lfo1Clock, Lfo1Rate],
            [Lfo2Shape, Lfo2Clock, Lfo2Rate],
        ]
        .into_iter()
        .enumerate()
        {
            let x = column(i);
            let c = ACCENTS[i];
            box_at(ui, rect(x, 110., 346., 224.));
            title(ui, x + 15., 132., if i == 0 { "LFO 1" } else { "LFO 2" }, c);
            self.list(ui, p, shape, rect(x + 108., 119., 121., 26.));
            self.list(ui, p, clock, rect(x + 235., 119., 99., 26.));
            let r = rect(x + 11., 158., 324., 106.);
            let g = r.shrink(8.);
            grid(ui, r, 8, 4);
            trace(
                ui,
                (0..=320)
                    .map(|j| {
                        let t = j as f32 / 320.;
                        let a = (t * 2.).fract();
                        let value = match p.get(shape) as u8 {
                            1 => 1. - (a * 2. - 1.).abs() * 2.,
                            2 => a * 2. - 1.,
                            3 => 1. - a * 2.,
                            4 => {
                                if a < 0.5 {
                                    1.
                                } else {
                                    -1.
                                }
                            }
                            5 => (a * 4.).floor() / 1.5 - 1.,
                            _ => (a * TAU).sin(),
                        };
                        pt(
                            g.left() + g.width() * t,
                            g.center().y - value * g.height() * 0.5,
                        )
                    })
                    .collect(),
                c,
            );
            if p.get(clock) == 0. {
                self.slider(ui, p, rect(x + 16., 278., 314., 35.), rate, "Free rate", c);
            } else {
                label(ui, x + 17., 297., "Tempo sync", 12., DIM);
                label(ui, x + 118., 297., param_text(*p, clock), 13., c);
                if pill(ui, rect(x + 237., 284., 94., 26.), "Free rate", false) {
                    p.set(clock, 0.);
                }
            }
        }
        self.envelope(ui, p, column(2), 110., true);
        box_at(ui, rect(12., 344., 1056., 258.));
        title(ui, 28., 369., "Note sequencer", SKY);
        self.list(ui, p, Pattern, rect(190., 355., 165., 28.));
        self.list(ui, p, Division, rect(363., 355., 122., 28.));
        let pat = p.get(Pattern) as usize;
        label(
            ui,
            530.,
            369.,
            if pat == 0 {
                "Choose a pattern to sequence each held note."
            } else {
                "Retriggered on note-on    /    Synced to host tempo"
            },
            12.,
            DIM,
        );
        let r = rect(27., 396., 660., 186.);
        grid(ui, r, 8, 4);
        let step = r.width() / 8.;
        let swing = p.get(Swing) / 100.;
        let mut x = r.left();
        for j in 0..8 {
            let w = step * if j % 2 == 0 { 1. + swing } else { 1. - swing };
            let c = if pat == 0 { INK } else { SKY };
            center(ui, x + w / 2., r.bottom() - 14., j + 1, 11., INK);
            if let Some((n, a)) = synth::layer::step(pat, j) {
                let y = r.bottom() - 40. - (n as f32 + 12.) / 43. * 106.;
                let len = (w * p.get(Gate) / 100. - 3.).max(4.);
                let amount = if pat == 0 { 0.3 } else { a * p.unit(Depth) };
                fill(
                    ui,
                    rect(x + 2., y, len, r.bottom() - y - 29.),
                    2,
                    tint(c, 0.16 * amount),
                );
                fill(ui, rect(x + 2., y, len, 4.), 2, tint(c, amount));
                center(ui, x + w * 0.5, y - 13., format!("{n:+}"), 12., c);
            }
            x += w;
        }
        for (i, (id, name)) in [
            (Gate, "Gate length"),
            (Depth, "Gate depth"),
            (Swing, "Swing"),
        ]
        .into_iter()
        .enumerate()
        {
            self.slider(
                ui,
                p,
                rect(711., 411. + i as f32 * 58., 334., 32.),
                id,
                name,
                SKY,
            );
        }
    }

    pub(super) fn matrix(&mut self, ui: &mut Ui, p: &mut Patch) {
        box_at(ui, rect(12., 110., 1056., 492.));
        title(ui, 30., 135., "Modulation matrix", VIOLET);
        label(
            ui,
            250.,
            135.,
            "Routes 5 – 8 add key tracking, steps, oscillator C, resonance and two more macros.",
            12.,
            DIM,
        );
        for (x, s) in [
            (35., "ROUTE"),
            (121., "SOURCE"),
            (385., "DESTINATION"),
            (709., "AMOUNT"),
        ] {
            label(ui, x, 174., s, 10.5, INK);
        }
        for (i, [src, dst, amount]) in ROUTES.into_iter().enumerate() {
            let y = 205. + i as f32 * 49.;
            let c = if p.get(src) == 0. {
                INK
            } else if i < 4 {
                VIOLET
            } else {
                MINT
            };
            line(ui, pt(30., y - 19.), pt(1050., y - 19.), 1., EDGE);
            label(ui, 43., y + 3., format!("{:02}", i + 1), 13., c);
            self.list(ui, p, src, rect(119., y - 12., 199., 30.));
            arrow(ui, pt(351., y + 2.), 1., c);
            self.list(ui, p, dst, rect(382., y - 12., 200., 30.));
            self.slider(ui, p, rect(608., y - 14., 427., 32.), amount, "", c);
        }
    }

    pub(super) fn effects(&mut self, ui: &mut Ui, p: &mut Patch) {
        for (j, (name, params)) in [
            (
                "01    Harmonics",
                [(Color, "Drive"), (Glue, "Multiband"), (Air, "High shelf")],
            ),
            (
                "02    Stereo chorus",
                [
                    (Chorus, "Wet"),
                    (StereoWidth, "Width"),
                    (BassMono, "Mono below"),
                ],
            ),
            (
                "03    Ping-pong delay",
                [(Delay, "Wet"), (Feedback, "Feedback"), (DelayTime, "Time")],
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let x = column(j);
            let c = ACCENTS[j];
            box_at(ui, rect(x, 110., 346., 245.));
            title(ui, x + 16., 135., name, c);
            let r = rect(x + 14., 162., 318., 75.);
            grid(ui, r, 8, 4);
            let g = r.shrink(7.);
            match j {
                0 => trace(
                    ui,
                    (0..=170)
                        .map(|k| {
                            let t = k as f32 / 170.;
                            let a = t * 2. - 1.;
                            let m = p.unit(Color);
                            let u = 1. + 10. * m;
                            let b = a * u;
                            pt(
                                g.left() + g.width() * t,
                                g.center().y
                                    - 30. * (a * (1. - m) + m * b / (1. + b * b).sqrt() / u.sqrt()),
                            )
                        })
                        .collect(),
                    c,
                ),
                1 => {
                    for i in -2..=2 {
                        trace(
                            ui,
                            (0..=150)
                                .map(|k| {
                                    let t = k as f32 / 150.;
                                    pt(
                                        g.left() + g.width() * t,
                                        g.center().y
                                            - (t * TAU * 2. + i as f32 * p.unit(Chorus) * 3.).sin()
                                                * 23.,
                                    )
                                })
                                .collect(),
                            if i == 0 { c } else { tint(c, 0.3) },
                        );
                    }
                }
                _ => {
                    for i in 0..10 {
                        let n = p.unit(Delay) * 0.66 * (p.get(Feedback) * 0.01).powi(i);
                        let x = g.left() + 10. + i as f32 * (15. + 5. * p.get(DelayTime));
                        if n > 0.0001 && x < g.right() {
                            let h = (1. + 90. * n).ln() / 4.51 * g.height();
                            line(ui, pt(x, g.bottom()), pt(x, g.bottom() - h), 4., c);
                        }
                    }
                }
            }
            if j == 2 {
                self.knob(ui, p, Delay, pt(x + 56., 299.), "Wet", c);
                self.knob(ui, p, Feedback, pt(x + 150., 299.), "Feedback", c);
                label(ui, x + 222., 264., "Division", 11.5, DIM);
                self.list(ui, p, DelayTime, rect(x + 211., 284., 118., 29.));
            } else {
                self.row(ui, p, rect(x + 8., 251., 330., 95.), &params, c);
            }
        }
        box_at(ui, rect(12., 365., 1056., 237.));
        title(ui, 29., 390., "04    Room reverb", SKY);
        let r = rect(28., 414., 472., 169.);
        let g = r.shrink(10.);
        grid(ui, r, 10, 4);
        for i in 0..154 {
            let t = i as f32 / 154.;
            let width = (0.45 + 0.55 * (i as f32 * 76.56).cos().abs())
                * (0.36 + 0.64 * p.unit(ReverbDiffusion));
            let h =
                width * p.unit(Space).sqrt() * g.height() * (-t * (7. - 5.5 * p.unit(Room))).exp();
            let x = g.left() + t * g.width();
            line(
                ui,
                pt(x, g.bottom()),
                pt(x, g.bottom() - h),
                1.6,
                tint(SKY, 1. - t * p.unit(ReverbDamping)),
            );
        }
        self.row(
            ui,
            p,
            rect(521., 415., 515., 112.),
            &[
                (Space, "Wet"),
                (Room, "Room size"),
                (ReverbDamping, "Damping"),
                (ReverbDiffusion, "Diffusion"),
            ],
            SKY,
        );
        label(
            ui,
            558.,
            556.,
            "Output width and mono bass are applied after the reverb.",
            12.,
            DIM,
        );
    }
}
