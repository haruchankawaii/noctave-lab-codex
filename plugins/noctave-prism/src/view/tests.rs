use super::*;
use crate::presets::factory;

fn mouse(c: &mut Canvas, p: &mut Patch, pos: Pos2, down: bool) {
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
    mouse(c, p, e::pos2(x, y), true);
    mouse(c, p, e::pos2(x, y), false);
    c.draw(p);
}
#[test]
fn editor_workflow() {
    let mut c = Canvas::default();
    let mut p = factory()[88].editions[0];
    c.draw(&mut p);
    for (x, name) in [
        (65., "oscillators"),
        (154., "voice"),
        (250., "motion"),
        (347., "matrix"),
        (423., "effects"),
        (517., "presets"),
    ] {
        if name == "motion" {
            p = factory()[187].editions[0];
        }
        if name == "matrix" {
            p = factory()[88].editions[0];
        }
        click(&mut c, &mut p, x, 79.);
        if let Some(dir) = std::env::var_os("PRISM_CAPTURE") {
            let path = std::path::Path::new(&dir);
            std::fs::create_dir_all(path).unwrap();
            let img = image::RgbImage::from_fn(WIDTH as u32, HEIGHT as u32, |x, y| {
                let v = c.pixels[(y * WIDTH as u32 + x) as usize];
                image::Rgb([(v >> 16) as u8, (v >> 8) as u8, v as u8])
            });
            img.save(path.join(format!("{name}.png"))).unwrap();
        }
    }
    // Select the second preset via the filtered browser.
    click(&mut c, &mut p, 93., 281.);
    click(&mut c, &mut p, 326., 251.);
    assert_eq!(p.get(P::Preset), 1.);
    click(&mut c, &mut p, 69., 80.);
    click(&mut c, &mut p, 780., 33.);
    assert_eq!(p, factory()[1].editions[2]);
    let level = p.unit(P::LevelC);
    click(&mut c, &mut p, 745., 131.);
    assert_eq!(p.unit(P::LevelC), 0.);
    click(&mut c, &mut p, 745., 131.);
    assert_eq!(p.unit(P::LevelC), level);
    click(&mut c, &mut p, 60., 583.);
    c.events.push(Event::Text("3.25k".into()));
    c.events.push(Event::Key {
        key: e::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: e::Modifiers::default(),
    });
    c.draw(&mut p);
    assert!(
        (p.get(P::Cutoff) - 3250.).abs() < 0.1,
        "{}",
        p.get(P::Cutoff)
    );
    let old = p.unit(P::MorphB);
    mouse(&mut c, &mut p, e::pos2(525., 214.), true);
    c.events.push(Event::PointerMoved(e::pos2(525., 165.)));
    c.draw(&mut p);
    mouse(&mut c, &mut p, e::pos2(525., 165.), false);
    assert!(p.unit(P::MorphB) > old);
}
