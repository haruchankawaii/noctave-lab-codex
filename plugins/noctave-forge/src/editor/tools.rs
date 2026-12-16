use super::*;
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread::JoinHandle;
pub(super) fn pick_file(ext: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        rfd::FileDialog::new()
            .add_filter(
                if ext == "wav" {
                    "Wave audio"
                } else if ext == "nforge" {
                    "Noctave Forge rig"
                } else {
                    "Neural Amp Modeler"
                },
                &[ext],
            )
            .pick_file()
    }
    #[cfg(not(windows))]
    {
        let _ = ext;
        None
    }
}

type Analysis = Result<(bool, String, Profile), String>;
struct Worker(Option<JoinHandle<Analysis>>);
impl Drop for Worker {
    fn drop(&mut self) {
        // The host can unload the DLL immediately after closing the editor.
        if let Some(t) = self.0.take() {
            let _ = t.join();
        }
    }
}
#[derive(Clone)]
pub(super) struct AnalysisJob(Arc<Mutex<Worker>>);
fn analyze(s: &mut State, task: impl FnOnce() -> Analysis + Send + 'static) {
    if s.task.is_some() {
        s.notify("Analysis already running");
        return;
    }
    match std::thread::Builder::new()
        .name("Forge analysis".into())
        .spawn(task)
    {
        Ok(t) => s.task = Some(AnalysisJob(Arc::new(Mutex::new(Worker(Some(t)))))),
        Err(_) => s.notify("Could not start analysis"),
    }
}
pub(super) fn service(s: &mut State, _p: &mut Patch) {
    let mut result = None;
    if let Some(job) = &s.task
        && let Ok(mut w) = job.0.lock()
        && w.0.as_ref().is_some_and(|t| t.is_finished())
    {
        result =
            w.0.take()
                .map(|t| t.join().unwrap_or_else(|_| Err("Analysis failed".into())));
    }
    if let Some(result) = result {
        s.task = None;
        match result {
            Ok((target, name, profile)) => {
                if target {
                    s.target = Some((name, profile))
                } else {
                    s.source = Some((name, profile))
                }
            }
            Err(e) => s.notify(e),
        }
    }
    if let Some(start) = s.start
        && let Some(m) = &s.monitor
        && m.chunks().saturating_sub(start) >= 400
    {
        s.start = None;
        match m.calibrate(start) {
            Ok(c) => s.calibration = Some(c),
            Err(e) => s.notify(e),
        }
    }
}
pub(super) fn calibrator(ui: &mut Ui, p: &mut Patch, s: &mut State, x: f32, y: f32) {
    let elapsed = s
        .start
        .zip(s.monitor.as_ref())
        .map(|(a, m)| m.chunks().saturating_sub(a));
    if let Some(elapsed) = elapsed {
        if button(ui, x, y, 101., 25., "Cancel", false).clicked() {
            s.start = None
        }
        left(
            ui,
            x + 113.,
            y + 12.,
            &if elapsed == 0 {
                "Waiting for live audio…".to_string()
            } else {
                format!("Measuring  ·  {:.1} / 4 s", elapsed as f32 * 0.01)
            },
            12.,
            GREEN,
        );
    } else {
        if button(ui, x, y, 97., 25., "Learn input", false)
            .on_hover_text("Measure raw input peaks for four seconds")
            .clicked()
        {
            if let Some(m) = &s.monitor {
                s.start = Some(m.chunks());
                s.calibration = None
            } else {
                s.notify("No live meter connection")
            }
        }
        if button(ui, x + 102., y, 78., 25., "Use DI", false)
            .on_hover_text("Calculate the trim for the selected built-in guitar take")
            .clicked()
        {
            match calibrate_di(&dry_take(s.take, 48000), 48000) {
                Ok(v) => s.calibration = Some(v),
                Err(e) => s.notify(e),
            }
        }
        if let Some(c) = s.calibration {
            left(
                ui,
                x + 191.,
                y + 12.,
                &format!("Trim {:+.1} dB", c.trim),
                12.3,
                GREEN,
            );
            if button(ui, x + 297., y, 74., 25., "Apply", true)
                .on_hover_text(format!(
                    "Peak {:.1} dBFS · {}",
                    c.peak,
                    c.gate
                        .map_or("Gate unchanged".into(), |v| format!("Gate {v:.1} dB"))
                ))
                .clicked()
            {
                c.apply(p);
                s.calibration = None;
                s.notify("Input calibrated");
            }
        }
    }
}
fn profile_file(s: &mut State, target: bool) {
    if let Some(path) = pick_file("wav") {
        analyze(s, move || {
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            Ok((target, name, Profile::wav(&path)?))
        })
    }
}
pub(super) fn matching(ui: &mut Ui, p: &mut Patch, files: &mut Assets, s: &mut State) {
    left(ui, 2., 13., "Tone Match", 18., TEXT);
    left(
        ui,
        130.,
        13.,
        "Compare isolated guitar recordings · level differences are removed.",
        12.5,
        MUTED,
    );
    if button(ui, 0., 41., 121., 28., "Capture rig", false)
        .on_hover_text("Analyze this rig using the DI selected in the sidebar, with match EQ off")
        .clicked()
    {
        let mut q = *p;
        q.0[MATCH] = 0.;
        q.0[14] = 0.;
        let f = files.clone();
        let k = s.take;
        analyze(s, move || {
            let frames = render_take(k, 48000, q, &f)?;
            Ok((
                false,
                format!("{} · {}", factory()[q.ix(0)].name, TAKES[k]),
                Profile::measure(&frames, 48000)?,
            ))
        })
    }
    if button(ui, 126., 41., 95., 28., "Source WAV", false).clicked() {
        profile_file(s, false)
    }
    if button(ui, 229., 41., 134., 28., "Reference WAV", false).clicked() {
        profile_file(s, true)
    }
    if button(
        ui,
        372.,
        41.,
        115.,
        28.,
        "Match tone",
        s.target.is_some() && s.source.is_some(),
    )
    .clicked()
    {
        if let (Some((_, a)), Some((_, b))) = (&s.source, &s.target) {
            for (j, v) in a.curve(b).into_iter().enumerate() {
                p.put(EQ + j, v)
            }
            p.put(MATCH, 75.);
            s.notify("Match applied · adjust the strength or edit any band");
        } else {
            s.notify("Capture a rig or load a source, then choose a reference WAV")
        }
    }
    if button(ui, 492., 41., 62., 28., "Reset", false).clicked() {
        for i in EQ..EQ + 10 {
            p.put(i, 0.)
        }
        p.put(MATCH, 0.);
    }
    left(ui, 575., 55., "Strength", 12., TEXT);
    readout(ui, p, MATCH, 695., 45., 88.);
    let mut graph = child(ui, 0., 82., 750., 188.);
    plot(&mut graph, s);
    rack(ui, 282., 112.);
    for (j, name) in [
        "80", "140", "250", "450", "800", "1k4", "2k5", "4k4", "7k2", "11k",
    ]
    .into_iter()
    .enumerate()
    {
        let x = 59. + j as f32 * 70.;
        dial(ui, p, EQ + j, x, 291., 43., name, ACC);
    }
    if s.task.is_some() {
        left(ui, 0., 416., "Analysing guitar…", 13., GREEN);
        ui.ctx().request_repaint();
    } else {
        left(ui, 1., 418., "Spectrum · post FX", 12., MUTED);
        left(
            ui,
            230.,
            418.,
            "Tone Match changes EQ only. Use the same phrase for the closest result.",
            12.,
            MUTED,
        );
    }
}
pub(super) fn plot(ui: &mut Ui, s: &mut State) {
    let g = ui.painter();
    g.rect_filled(rect(ui, 0., 0., 750., 188.), 6., BLACK);
    let name = |v: &Option<(String, Profile)>, fallback: &str| {
        v.as_ref().map_or_else(
            || fallback.to_owned(),
            |(n, _)| n.chars().take(35).collect(),
        )
    };
    left(
        ui,
        17.,
        20.,
        &format!("Source   {}", name(&s.source, "—")),
        12.,
        ACC,
    );
    left(
        ui,
        384.,
        20.,
        &format!("Target   {}", name(&s.target, "—")),
        12.,
        GOLD,
    );
    let area = rect(ui, 26., 41., 699., 119.);
    let x = |hz: f32| area.left() + (hz / 40.).log2() / 400f32.log2() * area.width();
    for freq in [80., 160., 320., 640., 1250., 2500., 5000., 10000.] {
        let at = x(freq);
        g.vline(at, area.y_range(), Stroke::new(0.7f32, LINE));
        let label = if freq < 1000. {
            format!("{freq:.0}")
        } else {
            format!("{}k", freq / 1000.)
        };
        g.text(
            pos2(at, area.bottom() + 12.),
            Align2::CENTER_CENTER,
            label,
            FontId::monospace(10.5),
            MUTED,
        );
    }
    for j in 0..=4 {
        g.hline(
            area.x_range(),
            area.top() + area.height() * j as f32 / 4.,
            Stroke::new(0.7f32, LINE),
        );
    }
    if let Some(m) = &s.monitor {
        let current = m.spectrum();
        if s.spectra.len() != current.len() {
            s.spectra = vec![-96.; current.len()]
        }
        for (j, (held, val)) in s.spectra.iter_mut().zip(current).enumerate() {
            *held = val.max(*held - 3.5);
            let x = area.left() + (j as f32 + 0.5) * area.width() / 64.;
            let h = ((*held + 88.) / 82.).clamp(0., 1.) * area.height();
            g.vline(
                x,
                area.bottom() - h..=area.bottom(),
                Stroke::new(7.5f32, C::from_rgb(54, 76, 80)),
            );
        }
    }
    if s.source.is_none() && s.target.is_none() && s.spectra.iter().all(|v| *v < -86.) {
        center(
            ui,
            375.,
            98.,
            "Capture your rig and choose a reference WAV",
            14.5,
            TEXT,
        );
        center(
            ui,
            375.,
            122.,
            "The green bars show the live output spectrum.",
            12.,
            MUTED,
        );
    }
    for (data, col) in [(&s.source, ACC), (&s.target, GOLD)] {
        if let Some((_, profile)) = data {
            let points: Vec<_> = BANDS
                .iter()
                .zip(profile.bands)
                .map(|(&f, v)| {
                    pos2(
                        x(f),
                        area.bottom() - ((v + 36.) / 54.).clamp(0., 1.) * area.height(),
                    )
                })
                .collect();
            for &p in &points {
                g.circle_filled(p, 3., col);
            }
            g.add(Shape::line(points, Stroke::new(1.8f32, col)));
        }
    }
}
pub(super) fn live(ui: &mut Ui, p: &mut Patch, files: &mut Assets, s: &mut State) {
    left(ui, 0., 12., "Performance", 18., TEXT);
    toggle(
        ui,
        p,
        158.,
        0.,
        129.,
        MIDI,
        if p.ix(MIDI) == 1 {
            "MIDI enabled"
        } else {
            "Enable MIDI"
        },
    );
    left(ui, 311., 12., "Channel", 12.5, MUTED);
    choose(ui, p, CHANNEL, 380., 0., 105.);
    if button(ui, 510., 0., 120., 26., "Performance", !s.mapping).clicked() {
        s.mapping = false;
    }
    if button(ui, 635., 0., 115., 26., "MIDI Learn", s.mapping).clicked() {
        s.mapping = true;
    }
    if s.mapping {
        return learn_panel(ui, p, files, s);
    }
    let cc = |i: usize| cc_label(files.midi.cc(i));
    let tags: [String; 17] = std::array::from_fn(cc);
    rack(ui, 42., 126.);
    for (j, label) in ["Home", "Clean", "Tight", "Lead"].into_iter().enumerate() {
        let x = 33. + 172. * j as f32;
        let selected = p.ix(1) == j;
        let r = rect(ui, x, 56., 163., 98.);
        let res = ui
            .interact(r, ui.id().with(("scene", j)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if res.clicked() {
            scene(s, p, files, j)
        }
        let g = ui.painter();
        g.rect(
            r,
            6.,
            if selected {
                C::from_rgb(64, 62, 92)
            } else {
                BG
            },
            Stroke::new(1f32, if selected || res.hovered() { ACC } else { LINE }),
            StrokeKind::Inside,
        );
        left(ui, x + 12., 77., options(1)[j], 18., TEXT);
        left(ui, x + 38., 77., label, 13., TEXT);
        lamp(g, r.right_top() + vec2(-15., 20.), selected, GREEN);
        left(ui, x + 12., 132., &tags[13 + j], 11., MUTED);
        let c = r.center() + vec2(20., 17.);
        for (k, col) in [
            (18, 19),
            (16, 138),
            (14, 202),
            (12, 60),
            (10, 171),
            (8, 125),
        ] {
            g.circle_filled(c, k as f32, C::from_gray(col));
        }
    }
    rack(ui, 177., 119.);
    for (j, (id, label)) in [
        (VOLUME, &format!("{} · Volume", tags[1])),
        (91, &format!("{} · Wet", tags[2])),
        (98, &format!("{} · Morph", tags[0])),
        (HOWL, &format!("{} · Feed", tags[5])),
        (8, &format!("{} · Space", tags[12])),
    ]
    .into_iter()
    .enumerate()
    {
        dial(ui, p, id, 99. + j as f32 * 139., 187., 49., label, ACC);
    }
    toggle(
        ui,
        p,
        0.,
        312.,
        119.,
        BOOST,
        &format!("{} · +3 dB", tags[6]),
    );
    toggle(
        ui,
        p,
        130.,
        312.,
        114.,
        14,
        &format!("{} · Bypass", tags[11]),
    );
    for i in 0..4 {
        toggle(
            ui,
            p,
            255. + i as f32 * 125.,
            312.,
            119.,
            SKIP + i,
            &format!("{} · Skip {}", tags[7 + i], i + 1),
        )
    }
    left(
        ui,
        0.,
        362.,
        &format!(
            "{} · Scene selection      {} · Drop Tune      Use 0 / 127 for footswitches.",
            tags[3], tags[4]
        ),
        12.4,
        TEXT,
    );
    left(
        ui,
        0.,
        385.,
        if s.vst {
            "Route MIDI to Forge in the host. Refresh its CC mappings after changing the channel."
        } else {
            "Enable MIDI only on the rigs you want to control. Select a MIDI input in Noctave Lab."
        },
        12.3,
        MUTED,
    );
    left(
        ui,
        0.,
        409.,
        "Scene CCs recall factory settings. Click a switch to recall your saved version.",
        12.3,
        MUTED,
    );
}

fn cc_label(cc: u8) -> String {
    if cc == crate::live::UNBOUND {
        "—".into()
    } else {
        format!("CC {cc}")
    }
}
fn learn_panel(ui: &mut Ui, p: &mut Patch, f: &mut Assets, s: &mut State) {
    use crate::live::{TARGETS, UNBOUND};
    if let (Some(i), Some(m)) = (s.learning, s.monitor.as_ref()) {
        match m.take_cc() {
            Ok(Some(cc)) => {
                f.midi.assign(i, cc);
                s.manual = cc;
                s.learning = None;
                s.notify(format!("{} assigned to CC {cc}", TARGETS[i].1));
            }
            Ok(None) => ui
                .ctx()
                .request_repaint_after(std::time::Duration::from_millis(40)),
            Err(()) => {
                s.learning = None;
                s.notify("Learn timed out · use Assign for manual mapping");
            }
        }
    }
    rack(ui, 42., 120.);
    let i = s.cc_slot;
    left(ui, 33., 68., "TARGET", 11., MUTED);
    left(ui, 33., 104., TARGETS[i].1, 18., TEXT);
    left(ui, 200., 68., "ASSIGNED", 11., MUTED);
    left(ui, 200., 104., &cc_label(f.midi.cc(i)), 16., ACC);
    let listening = s.learning.is_some();
    let cancel = |s: &mut State| {
        s.learning = None;
        if let Some(m) = &s.monitor {
            m.cancel_cc()
        }
    };
    if button(
        ui,
        295.,
        89.,
        117.,
        30.,
        if listening { "Cancel" } else { "Learn" },
        !listening,
    )
    .clicked()
    {
        if listening {
            cancel(s)
        } else if let Some(m) = &s.monitor {
            p.put(MIDI, 1.);
            m.arm_cc();
            s.learning = Some(i);
        } else {
            s.notify("This host has no local connection")
        }
    }
    left(ui, 430., 68., "MANUAL CC", 11., MUTED);
    ui.put(
        rect(ui, 430., 89., 66., 30.),
        DragValue::new(&mut s.manual).range(0..=119).speed(0.3),
    );
    if button(ui, 506., 89., 92., 30., "Assign", false).clicked() {
        cancel(s);
        if s.files_available() {
            f.midi.assign(i, s.manual);
            p.put(MIDI, 1.);
        } else {
            s.notify("This host has no local connection")
        }
    }
    if button(ui, 609., 89., 95., 30., "Unassign", false).clicked() {
        cancel(s);
        if s.files_available() {
            f.midi.assign(i, UNBOUND);
        }
    }
    left(
        ui,
        33.,
        140.,
        if listening {
            "Listening for a controller · move one knob or pedal within 12 seconds."
        } else {
            "Each CC controls one target. Assigning a used number moves it to the selected target."
        },
        12.,
        if listening { GREEN } else { MUTED },
    );
    left(ui, 0., 187., "Select a target", 14., TEXT);
    if button(ui, 612., 174., 138., 26., "Restore defaults", false).clicked() {
        cancel(s);
        if s.files_available() {
            f.midi = Default::default()
        }
    }
    let mut grid = child(ui, 0., 209., 750., 193.);
    ScrollArea::vertical()
        .id_salt("controller-list")
        .max_height(193.)
        .show_rows(&mut grid, 32., 16, |ui, rows| {
            for row in rows {
                ui.horizontal(|ui| {
                    for j in [2 * row, 2 * row + 1] {
                        let (r, res) = ui.allocate_exact_size(vec2(355., 32.), Sense::click());
                        ui.painter().rect_filled(
                            r,
                            4.,
                            if i == j {
                                C::from_rgb(56, 57, 82)
                            } else if res.hovered() {
                                LINE
                            } else {
                                PANEL
                            },
                        );
                        ui.painter().text(
                            r.left_center() + vec2(11., 0.),
                            Align2::LEFT_CENTER,
                            TARGETS[j].1,
                            FontId::proportional(13.),
                            TEXT,
                        );
                        ui.painter().text(
                            r.right_center() - vec2(12., 0.),
                            Align2::RIGHT_CENTER,
                            cc_label(f.midi.cc(j)),
                            FontId::monospace(12.),
                            ACC,
                        );
                        if res.clicked() {
                            cancel(s);
                            s.cc_slot = j;
                            if f.midi.cc(j) != UNBOUND {
                                s.manual = f.midi.cc(j)
                            }
                        }
                    }
                });
            }
        });
    left(
        ui,
        0.,
        424.,
        if s.vst {
            "Learn requires host MIDI Learn support. Use Assign for hosts supporting only VST3 MIDI mapping."
        } else {
            "Assignments are stored with the project and exported rigs. Enable MIDI only for the desired instances."
        },
        12.,
        MUTED,
    );
}
