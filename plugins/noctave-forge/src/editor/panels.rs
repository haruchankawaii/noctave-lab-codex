use super::*;
fn head(ui: &mut Ui, p: &mut Patch, slot: usize, top: f32, neural: bool) {
    let model = p.ix(15 + slot);
    let family = if neural {
        3
    } else {
        match model {
            0..=3 => 0,
            4..=11 => 1,
            12..=15 => 3,
            _ => 2,
        }
    };
    let r = rect(ui, 0., top, 750., 243.);
    let uv = if family < 3 {
        let (a, b) = [(0., 0.336), (0.337, 0.672), (0.673, 1.)][family];
        Rect::from_min_max(pos2(0., a), pos2(1., b))
    } else {
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
    };
    ui.painter().image(
        art(ui, if family < 3 { 0 } else { 3 }).id(),
        r,
        uv,
        C::WHITE,
    );
    let height = if family < 3 { 189. } else { 180. };
    let mut ids = [2, 28, 29, 30, 31, 32];
    if slot == 1 {
        ids[0] = 85
    }
    if neural {
        ids[5] = NAM_GAIN
    }
    for (j, i) in ids.into_iter().enumerate() {
        let x = 145. + j as f32 * 99.;
        let label = if neural && j == 5 {
            "LEVEL".to_owned()
        } else {
            PARAMS[i].name.to_uppercase()
        };
        rotary(ui, p, i, x, top + height, 34., C::from_rgb(255, 241, 210));
        center(
            ui,
            x,
            top + height + 23.,
            &label,
            10.3,
            if family <= 1 {
                C::from_gray(19)
            } else {
                C::WHITE
            },
        );
    }
}
fn direct_capture(p: &Patch, files: &Assets) -> bool {
    p.ix(NAM) == 1
        && files.capture != Capture::None
        && (p.ix(NAM_CAB) == 2 || p.ix(NAM_CAB) == 0 && files.capture.has_cab())
}
pub(super) fn quick(ui: &mut Ui, p: &mut Patch, files: &Assets, s: &mut State) {
    let neural = p.ix(NAM) == 1 && files.capture != Capture::None;
    head(ui, p, 0, 0., neural);
    dials(ui, p, &[2, 3, 4, 5, 6, 7, 8, 9], 0., 261., 750., 63., ACC);
    rule(ui, 0., 386., 750.);
    for (j, i) in [57, 15, 20, 66, 69, 73].into_iter().enumerate() {
        let x = 125. * j as f32;
        let label = if i == 15 && neural {
            "Neural amp".into()
        } else if i == 20 && direct_capture(p, files) {
            "NAM direct".into()
        } else if i == 20 && p.ix(IR_A) != 0 {
            PARAMS[IR_A].display(p.0[IR_A])
        } else {
            PARAMS[i].display(p.0[i])
        };
        if button(ui, x, 401., 112., 28., &label, false).clicked() {
            s.page = [1, 2, 3, 4, 4, 4][j];
            s.studio = 0;
            s.rig = 0;
            s.amp = 0;
            s.amp_tab = if p.ix(NAM) == 1 { 2 } else { 0 };
        }
        if j < 5 {
            center(ui, x + 118., 415., "›", 16., MUTED);
        }
    }
}
pub(super) fn rig(ui: &mut Ui, p: &mut Patch, s: &mut State) {
    tabs(
        ui,
        0.,
        0.,
        &["Pedalboard", "Guitar", "Input"],
        102.,
        &mut s.rig,
    );
    match s.rig {
        0 => pedals(ui, p, s),
        1 => guitar(ui, p),
        _ => input(ui, p, s),
    }
}
fn pedals(ui: &mut Ui, p: &mut Patch, s: &mut State) {
    left(ui, 403., 13., "Drag pedals to swap", 12., MUTED);
    left(ui, 552., 13., "Before amp", 12.5, TEXT);
    let mut sub = child(ui, 640., 0., 110., 26.);
    ComboBox::from_id_salt("pre")
        .width(106.)
        .selected_text(format!("{} pedals", p.ix(65)))
        .show_ui(&mut sub, |ui| {
            for k in 0..=4 {
                if ui
                    .selectable_label(p.ix(65) == k, format!("{k} before"))
                    .clicked()
                {
                    p.put(65, k as f32)
                }
            }
        });
    let g = ui.painter().clone();
    let board = rect(ui, 0., 41., 750., 274.);
    g.rect_filled(board, 7., C::from_rgb(8, 9, 12));
    let image = art(ui, 2);
    let mut target = None;
    for j in 0..4 {
        let x = 187.5 * j as f32;
        let center_x = x + 93.75;
        let pedal = p.ix(57 + j);
        let off = p.ix(SKIP + j) > 0;
        let on = pedal != 0 && !off;
        let kind = match pedal {
            1..=6 | 37..=42 => 0,
            7..=24 => 1,
            25..=36 | 43.. => 2,
            _ => 3,
        };
        let uv = vec2((kind % 2) as f32 * 0.5, (kind / 2) as f32 * 0.5);
        let body = rect(ui, x + 1.5, 44., 184.5, 269.);
        let sample = Rect::from_min_max(pos2(0.075, 0.) + uv, pos2(0.425, 0.5) + uv);
        g.image(
            image.id(),
            body,
            sample,
            if off || pedal == 0 {
                C::from_gray(159)
            } else {
                C::WHITE
            },
        );
        if j != 3 {
            let start = ui.max_rect().min + vec2(x + 175., 175.);
            for (colour, w, d) in [
                (C::from_gray(4), 6f32, 0.),
                (C::from_gray(69), 1.2f32, -1.5),
            ] {
                g.line_segment(
                    [start + vec2(0., d), start + vec2(25., d)],
                    Stroke::new(w, colour),
                );
            }
        }
        let grab = rect(ui, x + 18., 58., 151., 239.);
        // Reserve the centre for the rotary control, numeric readout and
        // footswitch. Sides and the entire engraved title bar remain handles.
        for (k, handle) in [
            rect(ui, x + 19., 56., 149., 23.),
            rect(ui, x + 22., 109., 31., 172.),
            rect(ui, x + 134., 109., 31., 172.),
            rect(ui, x + 24., 203., 139., 26.),
        ]
        .into_iter()
        .enumerate()
        {
            let res = ui
                .interact(handle, ui.id().with(("slide", j, k)), Sense::drag())
                .on_hover_cursor(CursorIcon::Grab);
            if res.drag_started() {
                s.drag_slot = Some(j)
            }
        }
        if s.drag_slot.is_some()
            && ui
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|pos| body.contains(pos))
        {
            target = Some(j);
            g.rect_stroke(grab, 10., Stroke::new(2f32, ACC), StrokeKind::Outside);
        }
        center(
            ui,
            center_x,
            69.,
            &format!(
                "0{}    /    {}",
                j + 1,
                if j < p.ix(65) { "PRE" } else { "POST" }
            ),
            11.,
            TEXT,
        );
        choose(ui, p, 57 + j, center_x - 66., 81., 132.);
        rotary(
            ui,
            p,
            61 + j,
            center_x,
            146.,
            54.,
            if on { GOLD } else { MUTED },
        );
        readout(ui, p, 61 + j, center_x, 181., 68.);
        lamp(
            &g,
            ui.max_rect().min + vec2(center_x, 219.),
            on,
            if kind == 1 { GOLD } else { GREEN },
        );
        let sw = ui
            .interact(
                rect(ui, x + 63., 232., 62., 52.),
                ui.id().with(("footswitch", j)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Click the footswitch to bypass this pedal");
        if sw.clicked() {
            if pedal != 0 {
                p.0[SKIP + j] = if off { 0. } else { 1. }
            } else {
                s.notify("Select an effect for this empty pedal")
            }
        }
        if sw.hovered() {
            g.circle_stroke(
                ui.max_rect().min + vec2(center_x, 257.),
                23.,
                Stroke::new(1.5f32, ACC),
            );
        }
    }
    if let Some(from) = s.drag_slot {
        if ui.input(|i| i.pointer.primary_released()) {
            if let Some(to) = target {
                for base in [57, 61, SKIP] {
                    p.0.swap(base + from, base + to)
                }
            }
            s.drag_slot = None;
        } else if !ui.input(|i| i.pointer.primary_down()) {
            s.drag_slot = None;
        } else if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            let proxy = ui
                .ctx()
                .layer_painter(LayerId::new(Order::Tooltip, ui.id().with("drag-pedal")));
            let r = Rect::from_center_size(pos + vec2(0., -32.), vec2(159., 39.));
            proxy.rect(r, 6., PANEL, Stroke::new(1.5f32, ACC), StrokeKind::Inside);
            proxy.text(
                r.center(),
                Align2::CENTER_CENTER,
                PARAMS[57 + from].display(p.0[57 + from]),
                FontId::proportional(14.),
                TEXT,
            );
        }
    }
    rack(ui, 326., 110.);
    left(ui, 34., 354., "PEDAL BUS", 12.5, ACC);
    left(ui, 34., 376., "Shared controls", 12., MUTED);
    toggle(ui, p, 34., 392., 111., 96, "Pre reverb");
    for (j, (id, label)) in [
        (93, "Tone"),
        (94, "Drive"),
        (95, "Speed"),
        (41, "Clean mix"),
        (6, "Tight"),
        (98, "Morph"),
    ]
    .into_iter()
    .enumerate()
    {
        dial(ui, p, id, 206. + j as f32 * 95., 334., 43., label, ACC);
    }
}
fn guitar(ui: &mut Ui, p: &mut Patch) {
    left(
        ui,
        493.,
        13.,
        "Before pedals and both amplifiers",
        12.,
        MUTED,
    );
    rack(ui, 42., 126.);
    rack(ui, 176., 126.);
    rack(ui, 310., 126.);
    for (y, t, tag) in [
        (42., "PICKUP", "Magnetic colour"),
        (176., "DROP TUNE", "Down to one octave"),
        (310., "FEEDBACK", "Sustained strings"),
    ] {
        left(ui, 36., y + 25., t, 14.5, GOLD);
        left(ui, 36., y + 48., tag, 12., MUTED);
    }
    choose(ui, p, PICK, 36., 122., 168.);
    choose(ui, p, DROP, 36., 256., 168.);
    choose(ui, p, OVERTONE, 36., 390., 168.);
    for (i, label, x, y) in [
        (PICK_POS, "Position", 281., 53.),
        (PICK_LOAD, "Cable load", 408., 53.),
        (42, "Warmth", 535., 53.),
        (43, "Definition", 662., 53.),
        (PALM, "Palm control", 281., 187.),
        (CHIME, "Harmonic lift", 408., 187.),
        (TOUCH, "Pick response", 535., 187.),
        (46, "Chug", 662., 187.),
        (HOWL, "Feedback", 281., 321.),
        (BLOOM, "Rise", 408., 321.),
        (54, "Sustain", 535., 321.),
        (55, "Fret noise", 662., 321.),
    ] {
        dial(ui, p, i, x, y, 54., label, GOLD);
    }
}
fn input(ui: &mut Ui, p: &mut Patch, s: &mut State) {
    left(
        ui,
        459.,
        13.,
        "Use a clean DI with a few hard pick attacks",
        12.,
        MUTED,
    );
    rack(ui, 42., 134.);
    left(ui, 37., 67., "INPUT CALIBRATION", 13., ACC);
    left(
        ui,
        37.,
        91.,
        "Play for four seconds and leave a quiet gap at the end.",
        12.7,
        TEXT,
    );
    calibrator(ui, p, s, 37., 122.);
    dial(ui, p, 10, 548., 58., 55., "Input", GREEN);
    dial(ui, p, 11, 664., 58., 55., "Gate", GREEN);
    rack(ui, 186., 120.);
    left(ui, 37., 217., "NOISE GATE", 13., GREEN);
    left(ui, 37., 240., "Keep the attack intact", 12., MUTED);
    dials(ui, p, &[12, HOLD, 97, 54, 55], 200., 195., 526., 51., GREEN);
    rack(ui, 316., 120.);
    left(ui, 37., 345., "INPUT & OUTPUT", 13., GOLD);
    toggle(ui, p, 37., 370., 117., 92, "Flip polarity");
    dials(ui, p, &[81, 82, 41, 91, 9], 200., 325., 526., 51., GOLD);
}
pub(super) fn amp(ui: &mut Ui, p: &mut Patch, files: &mut Assets, s: &mut State) {
    tabs(ui, 0., 0., &["A", "B"], 38., &mut s.amp);
    if s.amp == 1 && s.amp_tab == 2 {
        s.amp_tab = 0
    }
    tabs(
        ui,
        467.,
        0.,
        &["Power", "Routing", "Neural"],
        91.,
        &mut s.amp_tab,
    );
    if s.amp_tab == 2 {
        s.amp = 0
    }
    let b = s.amp;
    let neural = b == 0 && p.ix(NAM) == 1 && !matches!(files.capture, Capture::None);
    if neural {
        left(
            ui,
            99.,
            13.,
            &files.capture.name().chars().take(23).collect::<String>(),
            13.,
            GOLD,
        )
    } else {
        choose(ui, p, 15 + b, 96., 0., 179.);
    }
    left(ui, 296., 13., "A / B blend", 12., MUTED);
    readout(ui, p, 17, 407., 3., 71.);
    head(ui, p, b, 38., neural);
    for (j, i) in [
        2 + b * 83,
        28,
        29,
        30,
        31,
        if neural { NAM_GAIN } else { 32 },
    ]
    .into_iter()
    .enumerate()
    {
        readout(ui, p, i, 145. + j as f32 * 99., 286., 70.);
    }
    rack(ui, 318., 118.);
    match s.amp_tab {
        0 if neural => {
            left(ui, 34., 341., "CAPTURED POWER STAGE", 12., GOLD);
            left(
                ui,
                34.,
                365.,
                "The capture includes its own power amp.",
                12.,
                TEXT,
            );
            if button(ui, 34., 389., 153., 25., "Use Forge tubes", false).clicked() {
                p.put(NAM, 0.)
            }
            dials(ui, p, &[33, 3, NAM_GAIN, 17], 316., 328., 404., 46., GOLD);
        }
        0 => {
            left(ui, 34., 339., "POWER STAGE", 12., GOLD);
            choose(ui, p, 38, 34., 354., 116.);
            toggle(ui, p, 34., 392., 116., 39, "Bright");
            dials(
                ui,
                p,
                &[33, 34, 35, 36, 37, 40],
                158.,
                328.,
                563.,
                47.,
                GOLD,
            );
        }
        1 => {
            left(ui, 34., 344., "PARALLEL", 12.5, ACC);
            toggle(ui, p, 34., 363., 115., 83, "Phase B");
            left(ui, 34., 407., "0% blend = A", 12., MUTED);
            dials(ui, p, &[17, 98, 18, 19, 41, 6], 169., 328., 545., 47., ACC);
        }
        _ => neural_panel(ui, p, files, s),
    }
}
fn neural_panel(ui: &mut Ui, p: &mut Patch, files: &mut Assets, s: &mut State) {
    left(ui, 33., 338., "NEURAL AMP  /  A", 12., ACC);
    for (i, (name, capture)) in [
        ("Forge", Capture::None),
        ("Clean", Capture::Clean),
        ("Driven", Capture::Driven),
    ]
    .into_iter()
    .enumerate()
    {
        let active = if i == 0 {
            p.ix(NAM) == 0
        } else {
            files.capture == capture && p.ix(NAM) == 1
        };
        if button(ui, 33. + i as f32 * 75., 354., 70., 25., name, active).clicked() {
            if !s.files_available() {
                s.notify("This host has no local editor connection");
                continue;
            }
            if i > 0 {
                files.capture = capture;
                p.put(NAM_CAB, 0.)
            }
            p.put(NAM, if i > 0 { 1. } else { 0. });
        }
    }
    if button(
        ui,
        259.,
        354.,
        104.,
        25.,
        "Load .nam",
        matches!(files.capture, Capture::File(_)) && p.ix(NAM) > 0,
    )
    .clicked()
    {
        if !s.files_available() {
            s.notify("This host has no local editor connection")
        } else if let Some(path) = pick_file("nam") {
            match Attachment::load(&path, true) {
                Ok(n) => {
                    files.capture = Capture::File(n);
                    p.put(NAM, 1.);
                    p.put(NAM_CAB, 0.);
                    s.notify("NAM loaded on path A")
                }
                Err(e) => s.notify(e),
            }
        }
    }
    left(ui, 33., 405., "Cabinet", 12., MUTED);
    choose(ui, p, NAM_CAB, 105., 392., 131.);
    if button(ui, 259., 392., 104., 25., "Use loaded", false).clicked() {
        if files.capture != Capture::None {
            p.put(NAM, 1.);
        } else {
            s.notify("Load a capture first")
        }
    }
    dial(ui, p, NAM_GAIN, 426., 327., 47., "NAM level", ACC);
    left(
        ui,
        494.,
        345.,
        "Path A replaces the tube stages.",
        12.1,
        TEXT,
    );
    left(
        ui,
        494.,
        368.,
        "Auto skips the cab for full rigs.",
        12.1,
        MUTED,
    );
    left(
        ui,
        494.,
        391.,
        "Live uses lighter NAM variants",
        12.1,
        MUTED,
    );
    left(ui, 494., 408., "when supplied by the capture.", 12.1, MUTED);
}

fn microphone(g: &Painter, c: Pos2, kind: usize, angle: f32, dist: f32) {
    // A top-down mic and boom, pivoting around its capsule.
    let axis = Vec2::angled(1.57 - 0.74 * angle);
    let scale = 0.83 + 0.32 * dist;
    let across = vec2(axis.y, -axis.x);
    let point = |x: f32, y: f32| c + scale * (across * x + axis * y);
    let span = |x: f32, y0: f32, y1: f32, w: f32, colour: C| {
        g.line_segment([point(x, y0), point(x, y1)], Stroke::new(scale * w, colour));
    };
    let width = match kind {
        0 | 8 => 5.2,
        1 | 2 | 4 | 5 => 8.,
        3 | 6 | 7 | 9 => 10.,
        _ => 6.8,
    };
    span(1., 8., 110., 8., C::from_black_alpha(100));
    span(0., 33., 125., 4.2, C::from_gray(45));
    span(-1., 34., 125., 1.2, C::from_gray(144));
    span(0., 12., 51., width * 1.55, C::from_gray(18));
    span(-width * 0.25, 12., 51., width * 0.55, C::from_gray(64));
    span(-width * 0.46, 12., 51., 1., C::from_gray(139));
    span(0., 45., 47., width * 1.7, C::from_gray(142));
    span(0., 0., 20., width * 2., C::from_gray(36));
    for j in 0..10 {
        let y = j as f32 * 1.7 + 1.;
        g.line_segment(
            [point(-width + 1., y), point(width - 1., y)],
            Stroke::new(0.9f32, C::from_gray(if kind > 3 { 156 } else { 111 })),
        );
    }
    span(-width * 0.55, 0., 20., 1.4, C::from_white_alpha(115));
    span(0., 19., 22., width * 2.15, C::from_gray(13));
    span(0., 23., 24., width * 1.75, ACC);
    // Different baskets, yokes and shock mounts follow the actual axis.
    let line = |x: f32, y: f32, x2: f32, y2: f32, w: f32, col: C| {
        g.line_segment([point(x, y), point(x2, y2)], Stroke::new(w * scale, col));
    };
    match kind {
        1 | 4..=6 => {
            let bright = if kind == 1 {
                C::from_gray(105)
            } else {
                C::from_rgb(199, 185, 159)
            };
            let cap =
                [(-width, 0.), (width, 0.), (width, 26.), (-width, 26.)].map(|(x, y)| point(x, y));
            g.add(Shape::convex_polygon(
                cap.to_vec(),
                C::from_gray(26),
                Stroke::new(1.5f32, bright),
            ));
            for row in 1..13 {
                let y = row as f32 * 2.;
                line(-width + 1., y, width - 1., y, 0.7, bright);
            }
            for dx in [-1., 1.] {
                let x = (width + 3.) * dx;
                line(x, 13., x, 31., 2., bright);
                line(x, 31., 0., 34., 2., bright);
                g.circle_filled(point(x, 14.), 2.2 * scale, bright);
            }
            line(-width * 0.5, 0., -width * 0.5, 26., 1.4, bright);
        }
        7 | 9 => {
            span(0., 24., 51., width * 1.75, C::from_gray(138));
            span(-3., 24., 51., 3., C::from_gray(218));
            let metal = C::from_gray(171);
            for dx in [-1., 1.] {
                line(14. * dx, 27., 14. * dx, 52., 1.6, metal);
                line(14. * dx, 27., -9. * dx, 54., 1., metal);
            }
            for y in [27., 51.] {
                line(-14., y, 14., y, 1.7, metal);
            }
        }
        3 => {
            span(0., 1., 29., width * 2.1, C::from_gray(26));
            span(-5., 1., 28., 2.7, C::from_gray(55));
        }
        10 => {
            for dx in [-1., 1.] {
                line(0., 33., dx * 17., 9., 6., C::from_gray(82));
                line(dx * 17., 9., dx * 20., 2., 7., C::from_gray(168));
            }
        }
        _ => {}
    }
    g.circle_stroke(c, 13., Stroke::new(1.6f32, ACC));
    g.circle_filled(c, 2.5, C::WHITE);
}
pub(super) fn cab(ui: &mut Ui, p: &mut Patch, files: &mut Assets, s: &mut State) {
    let image = art(ui, 1);
    for j in 0..2 {
        let x = 381. * j as f32;
        let g = ui.painter().clone();
        let id = IR_A + j;
        let use_ir = p.ix(id) == 7;
        let direct = j == 0 && direct_capture(p, files);
        let bypass = direct || p.ix(id) == 0 && p.ix(20 + j) == 31;
        g.rect(
            rect(ui, x, 0., 369., 315.),
            6.,
            PANEL,
            Stroke::new(1f32, LINE),
            StrokeKind::Inside,
        );
        left(ui, x + 13., 21., if j == 0 { "A" } else { "B" }, 16., ACC);
        if direct {
            if button(ui, x + 39., 9., 186., 25., "NAM direct · enable cab", true).clicked() {
                p.put(NAM_CAB, 1.);
                if p.ix(id) == 0 && p.ix(20 + j) == 31 {
                    p.put(20 + j, 0.)
                }
            }
        } else if p.ix(id) > 0 {
            let name = if use_ir { "User IR" } else { "Greenback 4x12" };
            if button(
                ui,
                x + 37.,
                9.,
                190.,
                25.,
                &format!("{name}  ·  Back to stock"),
                false,
            )
            .on_hover_text("Restore the original cabinet. Imported IRs stay in Source.")
            .clicked()
            {
                p.put(id, 0.)
            }
        } else {
            choose(ui, p, 20 + j, x + 37., 9., 190.);
        }
        if button(ui, x + 240., 9., 117., 25., "Load IR…", use_ir)
            .on_hover_text("Mono or stereo WAV · up to 250 ms")
            .clicked()
        {
            if !s.files_available() {
                s.notify("This host has no local editor connection")
            } else if let Some(path) = pick_file("wav") {
                match Attachment::load(&path, false) {
                    Ok(ir) => {
                        files.ir[j] = Some(ir);
                        p.put(id, 7.);
                        if direct {
                            p.put(NAM_CAB, 1.)
                        }
                        if j == 1 && p.0[17] == 0. {
                            s.notify("IR loaded · raise Blend to hear path B")
                        } else {
                            s.notify("Cabinet IR loaded")
                        }
                    }
                    Err(e) => s.notify(e),
                }
            }
        }
        let r = rect(ui, x + 11., 48., 210., 210.);
        g.image(
            image.id(),
            r,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            if bypass { C::from_gray(85) } else { C::WHITE },
        );
        if bypass {
            if button(ui, x + 42., 140., 148., 26., "Enable cabinet", false).clicked() {
                if direct {
                    p.put(NAM_CAB, 1.)
                }
                if p.ix(id) == 0 && p.ix(20 + j) == 31 {
                    p.put(20 + j, 0.)
                }
            }
        } else {
            let res = ui
                .interact(r, ui.id().with(("cone", j)), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::Grab);
            if (res.dragged() || res.clicked())
                && let Some(pos) = res.interact_pointer_pos()
            {
                s.mic_left[j] = pos.x < r.center().x;
                p.0[24 + j] = ((pos.x - r.center().x).abs() / 77.).min(1.);
                p.0[26 + j] = ((pos.y - r.center().y) / 110. + 0.5).clamp(0., 1.);
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
            res.on_hover_text("Drag from the centre to the edge for colour · up/down for distance");
            let c = r.center()
                + vec2(
                    p.0[24 + j] * if s.mic_left[j] { -77. } else { 77. },
                    (p.0[26 + j] - 0.5) * 110.,
                );
            let clip = g.with_clip_rect(r);
            microphone(&clip, c, p.ix(22 + j), p.0[87], p.0[26 + j]);
        }
        left(ui, x + 233., 56., "SOURCE", 10.7, MUTED);
        let mut sub = child(ui, x + 232., 69., 124., 26.);
        ComboBox::from_id_salt(id)
            .width(124.)
            .selected_text(PARAMS[id].display(p.0[id]))
            .show_ui(&mut sub, |ui| {
                for (k, &name) in options(id).iter().enumerate() {
                    if ui
                        .add_enabled(
                            k < 7 || files.ir[j].is_some(),
                            Button::selectable(k == p.ix(id), name),
                        )
                        .clicked()
                    {
                        p.put(id, k as f32);
                        if direct {
                            p.put(NAM_CAB, 1.)
                        }
                    }
                }
            });
        left(ui, x + 233., 111., "MICROPHONE", 10.7, MUTED);
        if bypass {
            left(ui, x + 233., 136., "Bypassed", 12.5, MUTED)
        } else {
            choose(ui, p, 22 + j, x + 232., 124., 124.);
        }
        dial(ui, p, TRIM_A + j, x + 294., 163., 46., "Cab level", GOLD);
        if !bypass {
            left(ui, x + 14., 277., "Position", 11.3, MUTED);
            readout(ui, p, 24 + j, x + 105., 267., 68.);
            left(ui, x + 167., 277., "Distance", 11.3, MUTED);
            readout(ui, p, 26 + j, x + 258., 267., 68.);
        } else {
            left(ui, x + 14., 277., "Cabinet and mic bypassed", 12., MUTED)
        }
        let status = if direct {
            "Direct from neural amp"
        } else if j == 1 && p.0[17] + p.0[98] == 0. {
            "Raise blend to hear B"
        } else if use_ir {
            files.ir[j]
                .as_ref()
                .map(|f| f.name.as_str())
                .unwrap_or("Missing IR")
        } else if p.ix(id) > 0 {
            "Greenback 4x12  ·  Recorded IR"
        } else if p.ix(20 + j) < 15 {
            "Brutal 4x12  ·  Recorded IR"
        } else if p.ix(20 + j) == 31 {
            "Direct out"
        } else {
            "Modelled cabinet"
        };
        left(
            ui,
            x + 14.,
            301.,
            &status.chars().take(47).collect::<String>(),
            11.6,
            if direct { GOLD } else { MUTED },
        );
        if files.ir[j].is_some() && button(ui, x + 303., 266., 54., 23., "Clear", false).clicked() {
            files.ir[j] = None;
            if use_ir {
                p.put(id, 0.)
            }
        }
    }
    rack(ui, 325., 111.);
    left(ui, 34., 351., "MIC BUS", 12.6, ACC);
    toggle(ui, p, 34., 376., 104., 83, "Phase B");
    for (j, (i, label)) in [
        (86, "Mic blend"),
        (87, "Angle"),
        (88, "Offset"),
        (84, "Room"),
        (17, "A / B blend"),
        (7, "Width"),
    ]
    .into_iter()
    .enumerate()
    {
        dial(ui, p, i, 193. + j as f32 * 98., 333., 44., label, ACC);
    }
}
fn unit(
    ui: &mut Ui,
    p: &mut Patch,
    y: f32,
    title: &str,
    mode: usize,
    ids: &[usize],
    colour: C,
    remember: &mut usize,
) {
    rack(ui, y, 94.);
    let g = ui.painter().clone();
    let r = rect(ui, 31., y + 9., 156., 29.);
    let switch = ui
        .interact(r, ui.id().with(("rack-power", mode)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Switch this rack unit off or on");
    if p.ix(mode) != 0 {
        *remember = p.ix(mode)
    }
    if switch.clicked() {
        p.put(
            mode,
            if p.ix(mode) == 0 {
                (*remember).max(1) as f32
            } else {
                0.
            },
        )
    }
    let on = p.ix(mode) != 0;
    g.rect(
        r,
        4.,
        if switch.hovered() {
            LINE
        } else {
            C::from_black_alpha(53)
        },
        Stroke::new(
            1f32,
            if switch.hovered() {
                colour
            } else {
                C::from_white_alpha(20)
            },
        ),
        StrokeKind::Inside,
    );
    lamp(&g, ui.max_rect().min + vec2(45., y + 23.), on, colour);
    left(
        ui,
        58.,
        y + 23.,
        title,
        12.2,
        if on { colour } else { MUTED },
    );
    for j in 0..3 {
        let sx = 199. + 3. * j as f32;
        g.vline(
            ui.max_rect().left() + sx,
            rect(ui, 0., y + 17., 1., 60.).y_range(),
            Stroke::new(1.5f32, BLACK),
        );
    }
    choose(ui, p, mode, 33., y + 44., 157.);
    dials(
        ui,
        p,
        ids,
        205.,
        y + 5.,
        if mode == 69 { 375. } else { 514. },
        35.,
        colour,
    );
}
pub(super) fn studio(ui: &mut Ui, p: &mut Patch, s: &mut State) {
    tabs(
        ui,
        0.,
        0.,
        &["Studio rack", "Enhance", "Doubler Pro"],
        108.,
        &mut s.studio,
    );
    left(
        ui,
        495.,
        13.,
        "Signal follows the active routing",
        12.2,
        MUTED,
    );
    match s.studio {
        0 => {
            unit(
                ui,
                p,
                40.,
                "MODULATION",
                66,
                &[67, 68, 7],
                ACC,
                &mut s.rack_memory[0],
            );
            unit(
                ui,
                p,
                140.,
                "DELAY",
                69,
                &[70, 71, 72, 90],
                GREEN,
                &mut s.rack_memory[1],
            );
            let mut line = child(ui, 596., 147., 117., 79.);
            line.painter()
                .rect_filled(rect(&line, 0., 0., 117., 79.), 2., C::from_rgb(36, 39, 46));
            center(&line, 58., 18., "Tempo sync", 11.8, MUTED);
            choose(&mut line, p, 89, 4., 32., 109.);
            unit(
                ui,
                p,
                240.,
                if p.ix(96) == 1 {
                    "REVERB  ·  PRE"
                } else {
                    "REVERB  ·  POST"
                },
                73,
                &[74, 75, 76, 8],
                GOLD,
                &mut s.rack_memory[2],
            );
            rack(ui, 340., 94.);
            left(ui, 34., 362., "CREATIVE", 12.5, ACC);
            choose(ui, p, 77, 34., 383., 147.);
            dial(ui, p, 78, 238., 345., 35., "Texture", ACC);
            left(ui, 324., 362., "MASTER", 12.5, GREEN);
            choose(ui, p, 79, 324., 383., 151.);
            dial(ui, p, 80, 544., 345., 35., "Finish", GREEN);
            dial(ui, p, 9, 663., 345., 35., "Output", GREEN);
        }
        1 => {
            for (j, (label, ids, colour)) in [
                ("PICK & FEEL", [42, 43, 44, 45], ACC),
                ("LOW STRINGS", [46, 47, 48, 51], GOLD),
                ("HARMONICS", [49, 50, 52, 53], GREEN),
                ("DYNAMICS", [54, 55, TOUCH, CHIME], ACC),
            ]
            .into_iter()
            .enumerate()
            {
                let y = 40. + 100. * j as f32;
                rack(ui, y, 94.);
                left(ui, 34., y + 32., label, 12.3, colour);
                left(
                    ui,
                    34.,
                    y + 55.,
                    [
                        "Shape the attack",
                        "Control low end",
                        "Smooth the top",
                        "Follow the player",
                    ][j],
                    11.9,
                    MUTED,
                );
                dials(ui, p, &ids, 184., y + 5., 534., 35., colour);
            }
        }
        _ => {
            rack(ui, 40., 133.);
            left(ui, 34., 66., "GUITAR DOUBLER", 13., ACC);
            choose(ui, p, DOUBLE, 34., 83., 146.);
            left(
                ui,
                34.,
                137.,
                [
                    "Fixed 9 / 19 ms",
                    "Layered takes",
                    "L dry · R double",
                    "Two taps per side",
                ][p.ix(DOUBLE)],
                12.,
                MUTED,
            );
            for (j, (i, label)) in [
                (56, "Mix"),
                (GAP, "Separation"),
                (DRIFT, "Drift"),
                (TIMING, "Humanize"),
                (7, "Width"),
            ]
            .into_iter()
            .enumerate()
            {
                if j == 1 && p.ix(DOUBLE) == 0 {
                    center(ui, 458., 93., "Classic uses fixed timing.", 13.5, TEXT);
                    if button(ui, 367., 111., 182., 26., "Edit as layered takes", false).clicked() {
                        p.put(DOUBLE, 1.)
                    }
                }
                if p.ix(DOUBLE) == 0 && (1..=3).contains(&j) {
                    continue;
                }
                dial(ui, p, i, 240. + j as f32 * 109., 53., 56., label, ACC);
            }
            stereo_plot(ui, p);
            rack(ui, 319., 116.);
            left(ui, 34., 347., "FINISH", 12.5, GREEN);
            choose(ui, p, 79, 34., 368., 152.);
            dials(ui, p, &[80, 91, 9, 81, 82], 195., 329., 523., 46., GREEN);
        }
    }
}
fn stereo_plot(ui: &Ui, p: &Patch) {
    let graph = rect(ui, 0., 183., 750., 126.);
    ui.painter().rect_filled(graph, 6., BLACK);
    left(ui, 17., 201., "TAKE SPACING  /  ms", 11., MUTED);
    for i in 0..=7 {
        let x = 78. + i as f32 * 91.;
        ui.painter().vline(
            ui.max_rect().left() + x,
            rect(ui, 0., 220., 1., 78.).y_range(),
            Stroke::new(1f32, LINE),
        );
        center(ui, x, 211., &format!("{}", 10 * i), 10., MUTED);
    }
    for j in 0..2 {
        let y = 239. + j as f32 * 40.;
        left(ui, 26., y, if j == 0 { "L" } else { "R" }, 13., TEXT);
        rule(ui, 55., y, 656.);
        let bar = |t: f32, v: f32, c: C| {
            let h = 14. * v.sqrt();
            ui.painter()
                .rect_filled(rect(ui, 76. + t * 9.1, y - h, 4., h * 2.), 1., c);
        };
        let side = j as f32 * 2. - 1.;
        let mix = p.0[56];
        let mode = p.ix(DOUBLE);
        bar(0., if mode == 2 && j == 1 { 1. - mix } else { 1. }, GREEN);
        if mode != 2 || j == 1 {
            bar(
                if mode == 0 {
                    14. + side * 5.
                } else {
                    p.v(GAP) * (1. + side * 0.18)
                },
                mix,
                ACC,
            );
            if mode == 3 {
                bar(p.v(GAP) * 1.56, mix * 0.55, GOLD);
            }
        }
    }
}
