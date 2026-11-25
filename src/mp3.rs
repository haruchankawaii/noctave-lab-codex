//! Decode MP3 to the same lossless project asset format used by the WAV timeline.
use std::{
    fs::File,
    io::{BufWriter, ErrorKind},
    path::Path,
};
use symphonia::core::{
    audio::SampleBuffer,
    codecs::{CODEC_TYPE_MP3, DecoderOptions},
    errors::Error,
    formats::FormatOptions,
    io::MediaSourceStream,
    meta::MetadataOptions,
    probe::Hint,
};

pub(crate) fn decode_to_wav(path: &Path, destination: File) -> Result<(), String> {
    let input = File::open(path).map_err(|error| format!("Cannot open MP3: {error}"))?;
    let stream = MediaSourceStream::new(Box::new(input), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let result = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions {
                enable_gapless: true,
                ..Default::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(|error| format!("Cannot read MP3: {error}"))?;
    let mut format = result.format;
    let track = format
        .tracks()
        .iter()
        .find(|track| track.codec_params.codec == CODEC_TYPE_MP3)
        .ok_or("File does not contain an MP3 audio stream")?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|error| format!("Cannot initialize MP3 decoder: {error}"))?;
    let mut destination = Some(destination);
    let mut writer = None;
    let mut scratch: Option<SampleBuffer<f32>> = None;
    let mut written_samples = 0_u64;
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(Error::IoError(error)) if error.kind() == ErrorKind::UnexpectedEof => break,
            Err(error) => return Err(format!("Cannot read MP3 packet: {error}")),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = decoder
            .decode(&packet)
            .map_err(|error| format!("Cannot decode MP3: {error}"))?;
        if decoded.frames() == 0 {
            continue;
        }
        let spec = *decoded.spec();
        let channels = spec.channels.count();
        if channels == 0 || channels > 2 || spec.rate == 0 {
            return Err("MP3 audio must have a valid mono or stereo format".into());
        }
        let wav_spec = hound::WavSpec {
            channels: channels as u16,
            sample_rate: spec.rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let output = match &mut writer {
            Some(output) => output,
            None => writer.insert(
                hound::WavWriter::new(BufWriter::new(destination.take().unwrap()), wav_spec)
                    .map_err(|error| format!("Cannot create decoded WAV: {error}"))?,
            ),
        };
        if output.spec() != wav_spec {
            return Err("MP3 changes sample rate or channel layout partway through".into());
        }
        if scratch
            .as_ref()
            .is_none_or(|buffer| buffer.capacity() < decoded.capacity() * channels)
        {
            scratch = Some(SampleBuffer::new(decoded.capacity() as u64, spec));
        }
        let samples = scratch.as_mut().unwrap();
        samples.copy_interleaved_ref(decoded);
        written_samples += samples.samples().len() as u64;
        if written_samples * 4 > u64::from(u32::MAX) - 128 {
            return Err("Decoded MP3 is too large for a WAV project asset".into());
        }
        for &sample in samples.samples() {
            if !sample.is_finite() {
                return Err("MP3 decoder returned invalid audio".into());
            }
            output
                .write_sample(sample)
                .map_err(|error| format!("Cannot write decoded WAV: {error}"))?;
        }
    }
    writer
        .ok_or("MP3 source contains no audio frames")?
        .finalize()
        .map_err(|error| format!("Cannot finish decoded WAV: {error}"))
}
