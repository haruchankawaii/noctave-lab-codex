use noctave_forge::{Engine, factory};
use std::{
    fs::File,
    io::{BufWriter, Write},
};
fn main() {
    let mut args = std::env::args().skip(1);
    let mut input = hound::WavReader::open(args.next().expect("48k mono guitar WAV")).unwrap();
    assert_eq!(input.spec().sample_rate, 48000);
    assert_eq!(input.spec().channels, 1);
    let dry: Vec<_> = input
        .samples::<i16>()
        .map(|s| s.unwrap() as f32 / 32768.)
        .collect();
    let mut file = BufWriter::new(File::create(args.next().expect("stereo f32 output")).unwrap());
    let mut engine = Engine::new(48000.);
    // Optional one-based IDs allow retesting a small group against another take.
    let ids = args
        .map(|id| id.parse::<usize>().expect("numeric program ID"))
        .collect::<Vec<_>>();
    for (i, preset) in factory().iter().enumerate() {
        if !ids.is_empty() && !ids.contains(&(i + 1)) {
            continue;
        }
        engine.set_patch(preset.patch);
        engine.reset();
        let mut sum = 0.;
        let mut peak = 0f32;
        let mut stereo: Vec<_> = dry.iter().map(|&s| [s; 2]).collect();
        engine.process(&mut stereo);
        for y in stereo {
            for x in y {
                assert!(x.is_finite() && x.abs() <= 1.);
                peak = peak.max(x.abs());
                sum += x * x;
                file.write_all(&x.to_le_bytes()).unwrap();
            }
        }
        assert!(peak > 0.001, "{}", preset.name);
        println!(
            "{} | {:.2} dB RMS | {:.3} peak",
            preset.name,
            10. * (sum / (2 * dry.len()) as f32).log10(),
            peak
        );
    }
}
