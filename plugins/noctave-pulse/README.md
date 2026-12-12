# Noctave Pulse 1.0.0

Windows x64 VST3 drum rack with 60 kits, 16 audition pads and a chromatic 808. Filter by genre or search by name. Click the star to save favorites. Play and sequence notes on a MIDI track. Clicking a pad previews a hit through a running host and does not write MIDI.

| MIDI | Sound |
| --- | --- |
| 24-35 | Sub bass from C1 to B1 |
| 36-39 | Kick, rim, snare, clap |
| 40-43 | Ghost snare, low tom, closed hat, mid tom |
| 44-47 | Snap, high tom, open hat, shaker |
| 48-51 | Four-hit snare roll, wide crash, kit accent, ride |
| 52-55 | Crash, reverse cymbal, tambourine, woodblock |
| 56-59 | Cowbell, clave, low and high congas |
| 60-83 | Sub bass from C2 to B3 |

Numbers are MIDI note numbers. Pitches use A4 = 440 Hz. Drum hits ring out and the sub responds to note length up to the sample duration. New hats, kicks and sub notes choke the previous voice in their group. Roll spacing is fixed at 43 ms. Write individual hits for tempo-locked fills.

Drum tune leaves the sub in key. Humanize varies level and pitch except on kicks and bass. CC1 adds echo, CC11 controls expression and pitch bend spans two semitones each way. Five group levels feed a stereo output.

Run scripts/build-pulse.ps1 from the repository with Rust, Python, numpy and soundfile. The build verifies the SHA-256 of the CC0 archive or its cached copy in target. Keep the entire .vst3 folder intact. See THIRD_PARTY_NOTICES.txt and SAMPLE-MAP.json for sources.
