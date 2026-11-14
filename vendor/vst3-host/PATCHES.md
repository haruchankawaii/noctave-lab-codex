# Local transport patch

Upstream: [vst3-host 0.9.0](https://github.com/HelgeSverre/rust-vst3-host), crates.io source, MIT (see LICENSE).

This copy retains upstream source and its license. The DAW compiles with `default-features = false` and provides its own engine and audio device output.

Local extension: `Plugin::set_sample_position(i64)` updates the next in-process `ProcessContext.projectTimeSamples`, quarter-note time, and bar start. `continousTimeSamples` stays monotonic when the project seeks or loops. Musical position assumes the current constant tempo and time signature. The optional upstream process-isolation backend reports unsupported for this method: its IPC protocol has no absolute-position command, and this DAW does not enable that backend.

The regression test `absolute_seek_preserves_continuous_clock_and_sets_musical_bar` checks a 7/8 bar, an absolute seek, and continuous-clock preservation. Plugin ABI definitions and DSP pointer code are unchanged.

Tempo automation extension: `Plugin::set_musical_position(f64)` supplies the quarter-note and bar position from the DAW's integrated tempo map after an absolute sample seek. Musical time advances by each processed block's elapsed duration and current BPM, preserving phase through tempo changes instead of reinterpreting all previous samples at the new BPM. The in-process backend supports the method; the unused optional process-isolation backend reports unsupported. The regression test `explicit_musical_position_uses_automation_and_preserves_sample_clocks` covers independent musical/sample time, a 7/8 bar and a subsequent BPM change. DAW note-event PPQ positions use the supplied beat plus the event's sample offset.

Metadata correction: JUCE `moduleinfo.json` can include compatibility mappings for component controllers as well as audio processors (observed in installed Spitfire BBC and LABS). Targets are validated against all declared class IDs, with audio mappings retained for the audio-host API. Unknown targets, invalid IDs and parser collection/string bounds remain rejected. DAW tests cover controller mappings and unknown targets.

Windows editor additions: `PluginWindow::pump_events()` drains at most 32 thread messages with a 2 ms batch budget and without holding the plugin lock. A single synchronous vendor callback can exceed that budget; dispatch therefore runs on the DAW's dedicated instrument control-owner thread, independently of the DSP render worker. `open_hidden()` attaches to an invisible host parent for lifecycle testing; dismissal also recognizes a HWND destroyed externally. The small native message-pump/IsWindow calls use the same Win32 dependency and unsafe boundary as the upstream window implementation. Controller/window lifecycle stays on the plugin's initialization thread, while DSP uses the SDK's deferred controller synchronization path from the render worker.

Actual Windows verification: Dexed and Vital both passed hidden native attach, message servicing, detach, reattach and final close. Their offline audio/state smoke tests also passed. Hidden tests verify lifecycle, not every interaction within a vendor editor.

Two existing upstream SysEx unit-test fixtures cast the platform-dependent MIDI SysEx enum constant to the `DataEvent.type` field's `u32`. This fixes Windows test compilation; production event conversion is unchanged.
