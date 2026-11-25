//! Whole-track Freeze stores the main stereo pair followed by the assigned VST3
//! output pairs in port order. The project signature identifies that layout.
use super::{
    BLOCK, Renderer, prepare_frozen_cache_source, protect_render_destination, stream_mix_capture,
};
use crate::{model::Project, routing::MixerBus};
use std::{
    fs::{self, OpenOptions},
    io::BufWriter,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use uuid::Uuid;

pub(super) struct CachedOutputs {
    ports: Vec<usize>,
    samples: Vec<f32>,
    rate: u32,
}

impl CachedOutputs {
    pub fn read(path: &Path, ports: Vec<usize>) -> Result<Self, String> {
        let mut reader = hound::WavReader::open(path).map_err(|error| error.to_string())?;
        let spec = reader.spec();
        if usize::from(spec.channels) != (ports.len() + 1) * 2
            || spec.sample_format != hound::SampleFormat::Float
            || spec.bits_per_sample != 32
            || spec.sample_rate == 0
            || reader.duration() == 0
            || u64::from(reader.len()) * 4
                > path.metadata().map_err(|error| error.to_string())?.len()
        {
            return Err("The Freeze WAV does not match the instrument output layout".into());
        }
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(reader.len() as usize)
            .map_err(|error| format!("Cannot allocate instrument Freeze audio: {error}"))?;
        for sample in reader.samples::<f32>() {
            let value = sample.map_err(|error| error.to_string())?;
            if !value.is_finite() {
                return Err("The instrument Freeze WAV contains non-finite audio".into());
            }
            samples.push(value);
        }
        Ok(Self {
            ports,
            samples,
            rate: spec.sample_rate,
        })
    }

    pub fn fill(&self, port: usize, seconds: f64, rate: u32, left: &mut [f32], right: &mut [f32]) {
        let pair = if port == 0 {
            0
        } else if let Ok(index) = self.ports.binary_search(&port) {
            index + 1
        } else {
            return;
        };
        let stride = (self.ports.len() + 1) * 2;
        let start = seconds * f64::from(self.rate);
        let step = f64::from(self.rate) / f64::from(rate);
        let frame_count = self.samples.len() / stride;
        for (i, (left, right)) in left.iter_mut().zip(right).enumerate() {
            let position = start + i as f64 * step;
            let frame = position as usize;
            if frame >= frame_count {
                break;
            }
            let current = frame * stride + 2 * pair;
            let next = (frame + 1).min(frame_count - 1) * stride + 2 * pair;
            let fraction = (position - frame as f64) as f32;
            *left +=
                self.samples[current] + (self.samples[next] - self.samples[current]) * fraction;
            *right += self.samples[current + 1]
                + (self.samples[next + 1] - self.samples[current + 1]) * fraction;
        }
    }
}

pub(crate) fn render(
    project: &Project,
    directory: &Path,
    destination: &Path,
    rate: u32,
    byte_budget: u64,
    cancelled: Option<&AtomicBool>,
) -> Result<(), String> {
    let [track] = project.tracks.as_slice() else {
        return Err("Multi-output Freeze requires one instrument track".into());
    };
    let ports = project.routing.instrument_outputs(track.id);
    if track.plugin.is_none() || ports.is_empty() || !(8_000..=192_000).contains(&rate) {
        return Err(
            "Multi-output Freeze requires a routed VST3 instrument and a supported sample rate"
                .into(),
        );
    }
    let check_cancel = || {
        if cancelled.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            Err("Instrument Freeze cancelled".into())
        } else {
            Ok(())
        }
    };
    check_cancel()?;
    protect_render_destination(project, directory, destination)?;
    let mut source = prepare_frozen_cache_source(project)?;
    source.loop_region = None;
    source.routing.buses = ports
        .iter()
        .map(|&index| {
            let mut bus = MixerBus::new(format!("Output {}", index + 1));
            bus.instrument_input = Some(crate::routing::InstrumentOutput {
                track: track.id,
                index,
            });
            bus
        })
        .collect();
    source.version = source
        .version
        .max(crate::model::MIXER_ROUTING_PROJECT_VERSION);
    source.validate()?;
    let end = source.seconds_at_beat(source.playback_clip_end_beats());
    if !end.is_finite() || end <= 0.0 {
        return Err("The instrument track has no clips to freeze".into());
    }
    let channels = ((ports.len() + 1) * 2) as u16;
    let bytes_per_frame = u64::from(channels) * 4;
    // RIFF has a four-byte size field. Check both that bound and the session budget
    // before constructing a second native instrument, then account for tails too.
    let max_frames = byte_budget.min(u64::from(u32::MAX)).saturating_sub(128) / bytes_per_frame;
    if (end * f64::from(rate)).ceil() as u64 > max_frames {
        return Err("The multi-output Freeze exceeds the available cache budget".into());
    }
    let stem_ids: Vec<_> = std::iter::once(track.id)
        .chain(source.routing.buses.iter().map(|bus| bus.id))
        .collect();
    let renderer = Renderer::new(source, directory, rate)?;
    let active = renderer.tracks[0]
        .plugin
        .as_ref()
        .ok_or("The instrument could not be loaded for Freeze")?
        .output_ports();
    if let Some(port) = ports
        .iter()
        .find(|&&port| !active.iter().any(|active| active.index == port))
    {
        return Err(format!(
            "VST3 output {} is unavailable. Check the plug-in's routing before freezing.",
            port + 1
        ));
    }
    let partial = destination.with_file_name(format!("freeze-{}.partial.wav", Uuid::new_v4()));
    let result = (|| {
        let handle = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&partial)
            .map_err(|error| error.to_string())?;
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::new(BufWriter::new(handle), spec)
            .map_err(|error| error.to_string())?;
        let mut block = vec![0.0_f32; usize::from(channels) * BLOCK];
        let mut audible = false;
        stream_mix_capture(
            renderer,
            [0.0, end],
            true,
            check_cancel,
            |node, offset, frames| {
                let stride = usize::from(channels);
                if let Some(id) = node {
                    let pair = stem_ids
                        .iter()
                        .position(|&stem| stem == id)
                        .ok_or("Unexpected mixer channel in instrument Freeze")?;
                    for (index, frame) in frames.iter().enumerate() {
                        let first = index * stride + 2 * pair;
                        block[first..first + 2].copy_from_slice(frame);
                        audible |= frame.iter().any(|value| *value != 0.0);
                    }
                } else {
                    if offset.saturating_add(frames.len() as u64) > max_frames {
                        return Err("The multi-output Freeze, including its tail, exceeds the available cache budget".into());
                    }
                    // The capture visits every stem before the master for this block.
                    for &sample in &block[..stride * frames.len()] {
                        writer
                            .write_sample(sample)
                            .map_err(|error| error.to_string())?;
                    }
                    block.fill(0.0);
                }
                Ok(())
            },
        )?;
        if !audible {
            return Err("The instrument produced no audio to freeze. Check the loaded preset and MIDI mapping.".into());
        }
        writer.finalize().map_err(|error| error.to_string())?;
        check_cancel()?;
        fs::rename(&partial, destination)
            .map_err(|error| format!("Cannot publish instrument Freeze audio: {error}"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(partial);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::{Clip, Note, PluginRef, TrackKind, TrackRenderCache},
        routing::{self, InstrumentOutput},
    };

    #[test]
    fn frozen_outputs_reopen_without_the_plugin_and_still_follow_their_mixer_strips() {
        let dir = tempfile::tempdir().unwrap();
        let mut project = Project::new();
        project.bpm = 120.0;
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        track.plugin = Some(PluginRef {
            path: "Uninstalled.vst3".into(),
            name: "Original instrument".into(),
            class_id: "00112233445566778899AABBCCDDEEFF".into(),
            state: vec![1, 2, 3],
            parameters: Default::default(),
        });
        track.clips.push(Clip::midi(
            "MIDI source",
            0.0,
            2.0,
            vec![Note {
                pitch: 38,
                velocity: 0.8,
                start_beat: 0.0,
                length_beats: 0.25,
                string_position: None,
            }],
        ));
        let second_port = InstrumentOutput {
            track: id,
            index: 3,
        };
        routing::route_instrument_output(&mut project, second_port, None, Some("Room")).unwrap();
        routing::route_instrument_output(
            &mut project,
            InstrumentOutput {
                track: id,
                index: 1,
            },
            None,
            Some("Snare"),
        )
        .unwrap();
        let snare = project.routing.buses[1].id;
        let mut writer = hound::WavWriter::create(
            dir.path().join("frozen.wav"),
            hound::WavSpec {
                channels: 6,
                sample_rate: 8_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for _ in 0..12_000 {
            for sample in [0.05_f32, 0.02, 0.11, 0.09, 0.21, 0.19] {
                writer.write_sample(sample).unwrap();
            }
        }
        writer.finalize().unwrap();
        let signature = project.render_signature(project.find_track(id).unwrap());
        project.find_track_mut(id).unwrap().render_cache = Some(TrackRenderCache {
            path: "frozen.wav".into(),
            signature: signature.clone(),
            length_beats: 3.0,
            storage: crate::cache::CacheStorage::Persistent,
        });
        let portable = tempfile::tempdir().unwrap();
        let session_file = portable.path().join("Song.noctave.json");
        project.save_as(&session_file, dir.path()).unwrap();
        let mut reopened = Project::load(&session_file).unwrap();
        let mut renderer = Renderer::new(reopened.clone(), portable.path(), 8_000).unwrap();
        renderer.play();
        let mut output = [[0.0; 2]; 64];
        renderer.render(&[], &mut output).unwrap();
        assert!(renderer.tracks[0].plugin.is_none());
        assert!((output[0][0] - 0.37).abs() < 1e-6);
        assert!((output[0][1] - 0.30).abs() < 1e-6);

        let destination = routing::add_bus(&mut reopened, "Room return").unwrap();
        routing::route_instrument_output(&mut reopened, second_port, Some(destination), None)
            .unwrap();
        let snare = reopened.routing.find_bus_mut(snare).unwrap();
        snare.solo = true;
        snare.gain = 0.5;
        let track = reopened.find_track(id).unwrap();
        assert_eq!(track.plugin.as_ref().unwrap().state, [1, 2, 3]);
        assert_eq!(track.clips[0].effective_notes()[0].pitch, 38);
        assert_eq!(track.render_cache.as_ref().unwrap().signature, signature);
        renderer.set_project(reopened, portable.path()).unwrap();
        renderer.render(&[], &mut output).unwrap();
        assert!((output[0][0] - 0.055).abs() < 1e-6);
        assert!((output[0][1] - 0.045).abs() < 1e-6);
    }
}
