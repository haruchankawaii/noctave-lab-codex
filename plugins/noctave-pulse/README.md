# Noctave Pulse 1.2.0

Windows x64 VST3. The editor opens on Electronic kits. There are 36 electronic kits with 15 exclusive one-shots each on MIDI 36-47 and 49-51. MIDI 48 plays a four-hit roll from that kit. MIDI 52-59 accesses eight shared electronic extras. MIDI 24-35 and 60-83 play the shared legacy chromatic 808. Output trims are calibrated across kits. No preset pitch shifts or generated variants are used for this bank. Consult SAMPLE-MAP.json for the per-pad file list.

Select Recorded kits to use the acoustic bank. Each of the 12 kits has 15 separate groups of recordings and one four-stroke performance using two of those groups. The 16 pads show the actual instruments. Repeated hits cycle takes when available. Velocity selects a recorded layer where available and also controls gain. The presets use identical neutral settings with drive and room off. Use the category menu to recall the 60 Legacy 1.0 kits.

Click a pad to audition. Sequence MIDI 36-51 in the piano roll. MIDI 48 triggers a four-stroke roll with fixed 43 ms spacing. Write individual hits for tempo-locked fills. MIDI 52-59 provides shared extras (concert drum, rimshot, tom, bell tree, stomp, darbuka and two congas). MIDI 24-35 and 60-83 play the two shared recorded bass articulations across C1-B3 depending on kit. Drum tune leaves the bass in key. CC1 adds echo, CC11 controls expression and pitch bend spans two semitones each way.

Legacy 1.0 and 1.1 projects retain their original program on VST state restore. Legacy kits use electronic one-shots and chromatic 808s. External automation of the normalized Factory Preset parameter must be remapped if used, since the list grew to 108. New zero-based index = old index + 36 for 1.1 or + 48 for 1.0.

Run scripts/build-pulse.ps1 from the repository with Rust, Python 3.11+, numpy, scipy, soundfile and Windows tar with 7z support. Requires a matching Electric Bass.pcm in target/bass-bank, target/pulse-recordings or the Noctave Lab installation. The build checks all source hashes before packing. Keep the entire VST3 folder intact. See THIRD_PARTY_NOTICES.txt and SAMPLE-MAP.json for sources.
