# Noctave Pulse 1.1.0

Windows x64 VST3. The editor opens on Recorded kits. Each of the 12 kits has 15 separate groups of recordings and one four-stroke performance using two of those groups. The 16 pads show the actual instruments. Repeated hits cycle takes when available. Velocity selects a recorded layer where available and also controls gain. The presets use identical neutral settings with drive and room off. Use the category menu to recall the 60 Legacy 1.0 kits.

Click a pad to audition. Sequence MIDI 36-51 in the piano roll. MIDI 48 triggers a four-stroke roll with fixed 43 ms spacing. Write individual hits for tempo-locked fills. MIDI 52-59 provides shared extras (concert drum, rimshot, tom, bell tree, stomp, darbuka and two congas). MIDI 24-35 and 60-83 play the two shared recorded bass articulations across C1-B3 depending on kit. Drum tune leaves the bass in key. CC1 adds echo, CC11 controls expression and pitch bend spans two semitones each way.

Legacy 1.0 projects retain their original program on VST state restore. Legacy kits use electronic one-shots and chromatic 808s. External automation of the normalized Factory Preset parameter must be remapped if used, since the list grew from 60 to 72. New index = old index + 12.

Run scripts/build-pulse.ps1 from the repository with Rust, Python 3.11+, numpy, scipy, soundfile and Windows tar with 7z support. Requires a matching Electric Bass.pcm in target/bass-bank, target/pulse-recordings or the Noctave Lab installation. The build checks all source hashes before packing. Keep the entire VST3 folder intact. See THIRD_PARTY_NOTICES.txt and SAMPLE-MAP.json for sources.
