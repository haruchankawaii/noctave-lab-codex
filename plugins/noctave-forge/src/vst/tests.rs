use super::*;
#[test]
fn every_vst_patch_and_manual_edit_round_trips() {
    for p in factory() {
        let mut v = p.patch;
        v.put(6, 89.);
        assert_eq!(
            decode(&encode(v, &Assets::default()).unwrap()),
            Some((v, Assets::default()))
        );
    }
    let mut data = encode(Patch::defaults(), &Assets::default()).unwrap();
    data[8..12].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(decode(&data).is_none());
    assert!(decode(&data[..80]).is_none());
}

#[test]
fn vst_chunks_restore_legacy_and_portable_assets() {
    let mut patch = factory()[400].patch;
    let mut old = b"NFORGE01".to_vec();
    for v in &patch.0[..crate::LEGACY] {
        old.extend_from_slice(&v.to_le_bytes())
    }
    let (migrated, files) = decode(&old).unwrap();
    assert!(files.empty());
    assert_eq!(migrated.0[..crate::LEGACY], patch.0[..crate::LEGACY]);
    assert_eq!(migrated.v(crate::VOLUME), 100.);
    patch.put(crate::IR_A, 7.);
    patch.put(NAM, 1.);
    let asset = crate::Attachment::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("library/riffsmith-clean.nam"),
        true,
    )
    .unwrap();
    let files = Assets {
        midi: Default::default(),
        ir: [Some(crate::tests::sample_ir()), None],
        capture: crate::Capture::File(asset),
    };
    let mut bytes = encode(patch, &files).unwrap();
    assert!(bytes.len() > 300000);
    let (p, f) = decode(&bytes).unwrap();
    assert_eq!(p, patch);
    assert_eq!(f, files);
    assert!(f.capture.has_cab());
    bytes.pop();
    assert!(decode(&bytes).is_none());
    bytes[STATE_SIZE..STATE_SIZE + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(decode(&bytes).is_none());
}

#[test]
fn controller_pairs_one_processor_and_respects_midi_channel() {
    let processor = Processor(Link::new());
    let other = Processor(Link::new());
    let state = Rc::new(EditorState {
        patch: Cell::new(factory()[0].patch),
        link: Default::default(),
        files: Default::default(),
        handler: Default::default(),
    });
    let controller = ComWrapper::new(Controller(state.clone()));
    let port = controller.to_com_ptr::<IConnectionPoint>().unwrap();
    let mapping = controller.to_com_ptr::<IMidiMapping>().unwrap();
    unsafe {
        assert_eq!(processor.connect(port.as_ptr()), kResultOk);
        assert!(Arc::ptr_eq(&processor.monitor, &state.monitor().unwrap()));
        assert!(!Arc::ptr_eq(&other.monitor, &state.monitor().unwrap()));
        assert_eq!(
            processor.getBusCount(MediaTypes_::kEvent, BusDirections_::kInput),
            1
        );
        let mut value = 0;
        assert_eq!(
            mapping.getMidiControllerAssignment(0, 3, 80, &mut value),
            kResultFalse
        );
        state.set(MIDI, 1.);
        state.set(CHANNEL, 4. / 16.);
        assert_eq!(
            mapping.getMidiControllerAssignment(0, 3, 80, &mut value),
            kResultOk
        );
        assert_eq!(value, crate::SWITCH as u32);
        assert_eq!(
            mapping.getMidiControllerAssignment(0, 0, 80, &mut value),
            kResultFalse
        );
        assert_eq!(
            mapping.getMidiControllerAssignment(0, 3, 7, &mut value),
            kResultOk
        );
        assert_eq!(value, crate::VOLUME as u32);
        let learner = controller.to_com_ptr::<IMidiLearn>().unwrap();
        processor.monitor.arm_cc();
        assert_eq!(learner.onLiveMIDIControllerInput(0, 1, 65), kResultFalse);
        assert_eq!(learner.onLiveMIDIControllerInput(0, 3, 65), kResultOk);
        assert_eq!(processor.monitor.take_cc(), Ok(Some(65)));
        let mut updated = Assets::default();
        updated.midi.assign(17, 65);
        assert!(state.commit_files(updated));
        assert_eq!(
            mapping.getMidiControllerAssignment(0, 3, 65, &mut value),
            kResultOk
        );
        assert_eq!(value, 2);
        let mut setup: ProcessSetup = std::mem::zeroed();
        setup.sampleRate = 44100.;
        setup.maxSamplesPerBlock = 512;
        assert_eq!(processor.setupProcessing(&mut setup), kResultOk);
        let assets = Assets {
            capture: crate::Capture::Driven,
            ..Default::default()
        };
        assert!(state.commit_files(assets.clone()));
        assert_eq!(*processor.engine.lock().unwrap().files(), assets);
        assert!(other.engine.lock().unwrap().files().empty());
        state.set(NAM, 1.);
        processor.predict_latency(state.patch.get());
        assert_eq!(processor.getLatencySamples(), 32);
        assert_eq!(port.disconnect(ptr::null_mut()), kResultOk);
        assert!(state.monitor().is_none());
        assert!(!state.commit_files(Assets::default()));
    }
}

#[test]
fn audition_never_enters_project_delay_lines_or_bounces() {
    let processor = Processor(Link::new());
    let patch = factory()[400].patch;
    processor.engine.lock().unwrap().set_patch(patch);
    let run = |mode: i32, state: Option<u32>| unsafe {
        let mut left = [0f32; 512];
        let mut right = [0f32; 512];
        let mut buffers = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut out: AudioBusBuffers = std::mem::zeroed();
        out.numChannels = 2;
        out.__field0.channelBuffers32 = buffers.as_mut_ptr();
        let mut data: ProcessData = std::mem::zeroed();
        data.processMode = mode;
        data.numSamples = 512;
        data.numOutputs = 1;
        data.outputs = &mut out;
        let mut ctx: ProcessContext = std::mem::zeroed();
        if let Some(state) = state {
            ctx.state = state;
            data.processContext = &mut ctx;
        }
        assert_eq!(processor.process(&mut data), kResultOk);
        left.into_iter()
            .chain(right)
            .map(f32::abs)
            .fold(0., f32::max)
    };
    use ProcessContext_::StatesAndFlags_::{kPlaying, kRecording};
    use ProcessModes_::{kOffline, kRealtime};
    for (mode, state) in [
        (kRealtime, Some(kPlaying as u32)),
        (kRealtime, Some(kRecording as u32)),
        (kOffline, Some(0)),
        (kRealtime, None),
    ] {
        processor.monitor.audition.store(257, Ordering::Release);
        processor.prepare_preview(patch, &Assets::default());
        let peak = (0..32).map(|_| run(kRealtime, Some(0))).fold(0., f32::max);
        assert!(peak > 0.001, "audition should sound with stopped transport");
        for _ in 0..6 {
            assert_eq!(run(mode, state), 0., "DI leaked into project")
        }
        assert_eq!(processor.monitor.audition.load(Ordering::Acquire), 0);
    }
}

#[test]
fn mono_di_drives_the_same_rig_with_mono_or_stereo_output() {
    let processor = Processor(Link::new());
    let mut expected = crate::dry_take(3, 48000);
    expected.truncate(5000);
    let mut engine = Engine::new(48000.);
    let dry: Vec<f32> = expected.iter().map(|x| x[0]).collect();
    engine.process(&mut expected);
    for stereo in [true, false] {
        let mut left = dry.clone(); // mono, in place on the left bus
        let mut right = vec![-0.44f32; dry.len()];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut input = SpeakerArr::kMono;
        let mut output = if stereo {
            SpeakerArr::kStereo
        } else {
            SpeakerArr::kMono
        };
        unsafe {
            processor.setProcessing(0);
            assert_eq!(
                processor.setBusArrangements(&mut input, 1, &mut output, 1),
                kResultOk
            );
            let mut info: BusInfo = std::mem::zeroed();
            assert_eq!(
                processor.getBusInfo(MediaTypes_::kAudio, BusDirections_::kInput, 0, &mut info),
                kResultOk
            );
            assert_eq!(info.channelCount, 1);
            let mut arrangement = 0;
            processor.getBusArrangement(BusDirections_::kOutput, 0, &mut arrangement);
            assert_eq!(arrangement, output);
            let mut incoming: AudioBusBuffers = std::mem::zeroed();
            let mut outgoing: AudioBusBuffers = std::mem::zeroed();
            incoming.__field0.channelBuffers32 = channels.as_mut_ptr();
            outgoing.__field0.channelBuffers32 = channels.as_mut_ptr();
            incoming.numChannels = 1;
            outgoing.numChannels = if stereo { 2 } else { 1 };
            let mut data: ProcessData = std::mem::zeroed();
            data.numSamples = dry.len() as i32;
            data.numInputs = 1;
            data.numOutputs = 1;
            data.inputs = &mut incoming;
            data.outputs = &mut outgoing;
            assert_eq!(processor.process(&mut data), kResultOk);
        }
        for (j, &[a, b]) in expected.iter().enumerate() {
            assert_eq!(left[j], if stereo { a } else { (a + b) * 0.5 });
            assert_eq!(right[j], if stereo { b } else { -0.44 });
        }
    }
}
