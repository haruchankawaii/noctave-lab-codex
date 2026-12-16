//! Compare the two built-in NAM captures on the same real DI phrases.
//! Gain and the rest of the chain stay fixed when changing amp models.
use noctave_forge::*;
fn level(engine: &mut Engine, dry: &[[f32; 2]], p: Patch) -> (f32, f32) {
    engine.set_patch(p);
    engine.reset();
    let mut x = dry.to_vec();
    engine.process(&mut x);
    let rms = x.iter().flatten().map(|v| v * v).sum::<f32>() / (x.len() * 2) as f32;
    let peak = x.iter().flatten().map(|x| x.abs()).fold(0., f32::max);
    assert!(peak.is_finite() && peak <= 1. && rms >= 0.);
    (10. * rms.max(1e-14).log10(), 20. * peak.max(1e-7).log10())
}
fn main() {
    let mut heads = [Capture::Clean, Capture::Driven].map(|capture| {
        let mut engine = Engine::new(48000.);
        engine
            .set_assets(&Assets {
                capture,
                ..Default::default()
            })
            .unwrap();
        engine
    });
    println!("Take,Gain,CleanRms,DrivenRms,Difference,CleanPeak,DrivenPeak");
    for (id, name) in TAKES.iter().chain([&"Silence"]).enumerate() {
        let mut x = dry_take(id, 48000);
        x.resize(96000, [0.; 2]);
        let prog = std::env::args()
            .nth(1)
            .map(|s| s.parse::<usize>().unwrap())
            .unwrap_or_default();
        let mut p = factory()[prog].patch;
        p.put(NAM, 1.);
        p.put(17, 0.);
        p.put(41, 0.);
        p.put(8, 0.);
        for gain in [p.v(2), 50., 80.] {
            p.put(2, gain);
            let [(a, ap), (b, bp)] = heads.each_mut().map(|e| level(e, &x, p));
            println!("{name},{gain},{a:.2},{b:.2},{:.2},{ap:.2},{bp:.2}", b - a)
        }
    }
}
