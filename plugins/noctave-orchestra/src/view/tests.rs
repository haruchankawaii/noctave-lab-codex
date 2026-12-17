use super::*;
use crate::monitor::Monitor;
use crate::patch::{P, PARAMS};
use std::sync::Arc;
fn mouse(c: &mut Canvas, p: &mut Patch, x: f32, y: f32, down: bool) {
    let pos = e::pos2(x, y);
    c.events.push(Event::PointerMoved(pos));
    c.events.push(Event::PointerButton {
        pos,
        button: e::PointerButton::Primary,
        pressed: down,
        modifiers: e::Modifiers::default(),
    });
    c.draw(p);
}
fn click(c: &mut Canvas, p: &mut Patch, x: f32, y: f32) {
    mouse(c, p, x, y, true);
    mouse(c, p, x, y, false);
    c.draw(p);
}
fn capture(c: &Canvas, name: &str) {
    if let Some(dir) = std::env::var_os("ORCHESTRA_CAPTURE") {
        let path = std::path::Path::new(&dir);
        std::fs::create_dir_all(path).unwrap();
        image::RgbImage::from_fn(WIDTH as u32, HEIGHT as u32, |x, y| {
            let a = c.pixels[(y * WIDTH as u32 + x) as usize];
            image::Rgb([(a >> 16) as u8, (a >> 8) as u8, a as u8])
        })
        .save(path.join(format!("{name}.png")))
        .unwrap();
    }
}
fn key(c: &mut Canvas, p: &mut Patch, key: e::Key) {
    for pressed in [true, false] {
        c.events.push(Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        });
        c.draw(p);
    }
}
#[test]
fn studio_desk() {
    let mut c = Canvas::default();
    let mut p = Patch::from_program(0);
    let monitor = Monitor::register();
    c.panel.refresh(Arc::downgrade(&monitor), false);
    c.draw(&mut p);
    c.draw(&mut p);
    capture(&c, "ensemble");
    click(&mut c, &mut p, 345., 383.);
    assert_eq!(p.plain(P::DeskI), 0.);
    click(&mut c, &mut p, 1018., 31.);
    assert_eq!(p, Patch::from_program(0));
    mouse(&mut c, &mut p, 682., 623., true);
    assert!(monitor.command().is_some());
    mouse(&mut c, &mut p, 682., 623., false);
    assert_eq!(monitor.command(), None);
    click(&mut c, &mut p, 303., 89.);
    click(&mut c, &mut p, 97., 217.);
    assert_eq!(p.program(), 32);
    capture(&c, "strings");
    click(&mut c, &mut p, 442., 383.);
    assert_eq!(p.plain(P::StringArt), 1.);
    click(&mut c, &mut p, 375., 291.);
    assert_eq!(p.program(), 33);
    click(&mut c, &mut p, 79., 145.);
    c.events.push(Event::Text("violin".into()));
    c.draw(&mut p);
    key(&mut c, &mut p, e::Key::Enter);
    assert!(crate::patch::PRESETS[p.program()].name.contains("Violin"));
    click(&mut c, &mut p, 66., 87.);
    for (index, name) in [
        (113, "brass"),
        (112, "woods"),
        (219, "voices"),
        (299, "percussion"),
        (408, "harp"),
        (420, "organ"),
        (411, "mallets"),
        (421, "long-title"),
    ] {
        p = Patch::from_program(index);
        c.events.push(Event::PointerGone);
        c.draw(&mut p);
        c.draw(&mut p);
        capture(&c, name);
    }
    click(&mut c, &mut p, 418., 480.);
    c.events.push(Event::Text("79".into()));
    c.draw(&mut p);
    key(&mut c, &mut p, e::Key::Enter);
    assert_eq!(p.plain(P::Dynamics), 79.);
    p.apply(0, PARAMS[0].normalized(112.));
    click(&mut c, &mut p, 997., 386.);
    capture(&c, "details");
    click(&mut c, &mut p, 495., 443.);
    capture(&c, "space");
}
