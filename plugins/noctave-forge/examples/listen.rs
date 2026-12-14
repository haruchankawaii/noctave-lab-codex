//! Render side-by-side listening examples from the same mono 48 kHz guitar take.
use noctave_forge::{Engine, factory};
fn main() {
    let mut args = std::env::args_os().skip(1);
    let mut input = hound::WavReader::open(args.next().expect("48 kHz mono WAV")).unwrap();
    assert_eq!(input.spec().sample_rate, 48000);
    assert_eq!(input.spec().channels, 1);
    let dir = std::path::PathBuf::from(args.next().expect("output folder"));
    std::fs::create_dir_all(&dir).unwrap();
    let dry: Vec<_> = input
        .samples::<i16>()
        .map(|s| [s.unwrap() as f32 / 32768.; 2])
        .collect();
    let mut engine = Engine::new(48000.);
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48000,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut demo = hound::WavWriter::create(dir.join("Forge - A B.wav"), spec).unwrap();
    for (j, id) in [
        None,
        Some(0),
        Some(80),
        Some(180),
        Some(320),
        Some(340),
        Some(366),
        Some(400),
        Some(440),
        Some(460),
    ]
    .into_iter()
    .enumerate()
    {
        let mut audio = dry.clone();
        let name = if let Some(id) = id {
            let voice = &factory()[id];
            engine.set_patch(voice.patch);
            engine.reset();
            engine.process(&mut audio);
            voice.name
        } else {
            "Clean DI"
        };
        let mut file =
            hound::WavWriter::create(dir.join(format!("{j:02} {name}.wav")), spec).unwrap();
        let peak = audio.iter().flatten().fold(0f32, |m, x| m.max(x.abs()));
        let rms =
            (audio.iter().flatten().map(|x| x * x).sum::<f32>() / (audio.len() * 2) as f32).sqrt();
        assert!(rms > 0.00001);
        let level = (0.095 / rms).min(0.86 / peak);
        let end = audio.len();
        for (i, frame) in audio.into_iter().enumerate() {
            let fade = ((end - i) as f32 / 14400.).min(1.);
            for x in frame {
                let s = (x * level * fade * 8388607.) as i32;
                file.write_sample(s).unwrap();
                demo.write_sample(s).unwrap();
            }
        }
        file.finalize().unwrap();
        println!("{name} peak {peak:.3}, rms {rms:.4}");
    }
    demo.finalize().unwrap();
}
