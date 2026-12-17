# Noctave Orchestra

A Windows x64 VST3 instrument for Noctave Lab and other hosts. MIDI input, stereo output. No network connection or sample extraction is required during playback.

## Playing

Open the library and select a section. Search by preset, family, or category. Use the star beside a name to keep it in Favorites. The left and right buttons on the illustration step through the filtered list. Arrow keys move through the list when the search and value fields are inactive.

- **Ensemble** has 32 keyboard scores. Registers overlap across the keyboard. Some accents enter only on stronger notes. Toggle a section name to mute or restore that part.
- **Strings, Woodwinds, Brass, and Percussion** offer articulation buttons. The seven gold keys at MIDI 12–18 select articulations in button order on section patches. Actual recordings and their natural ranges vary by instrument.
- **Voices** includes soloists, choirs and vocal effects. Select the first vowel in the main row, choose the second in Details, and adjust Vowel mix. CC1 can move between vowels on held notes.
- **Harp, Keys, Mallets and Double Bass 1958** draw on 737 additional recordings. The register guide is in concert pitch. Organ pedal stops cover the bottom octave. Repeated pizzicato alternates four recorded takes at each of four dynamic layers. Arco alternates bow direction at five layers.

Use the four controls for the current sound. Drag vertically, hold Shift for finer motion, double-click to reset a control, or click its value and type a number. Values in milliseconds also accept seconds with an s suffix. Reset restores the active factory preset. Details groups performance, tone and space controls.

CC1 controls section-specific expression, CC11 controls level, CC64 holds notes, and pitch bend uses the selected range. The blue line suggests a useful register. The onscreen keys audition notes in hosts that connect the VST3 processor and editor and run real-time processing. An isolated editor without this connection still accepts MIDI from the host. Audition commands are excluded from offline rendering and saved states.

## Sessions and installation

Keep the entire **Noctave Orchestra.vst3** directory together, including Contents/Resources. One program is loaded per instance. Use additional tracks to write independent parts. The banks are read-only file mappings, with one library per loaded module and shared operating system pages across processes.

Noctave Lab recognizes the old Strings, Winds, Voices and Cinematic Percussion classes and restores their saved patches. Existing editor stars are imported once. The VST3 module advertises replacement classes and remaps non-program parameter IDs. Third-party host support varies. Keep a backup before migrating projects in a different host. An old program automation lane in another host needs manual conversion because the normalized range changed.

The 432 factory entries have stable positions. In one-based order the ranges are Ensemble 1–32, Strings 33–112, Winds and brass 113–219, Voices 220–299, Cinematic Percussion 300–408 and additional recordings 409–432. The browser can group entries differently.

## Rebuilding

Run `./scripts/build-orchestra.ps1` from the Noctave Lab checkout on Windows with Rust MSVC, Python, NumPy, SciPy, SoundFile and curl. The source preparation scripts fetch recordings and prepare the five banks. The Gallery build was verified with Python 3.12, NumPy 2.5.5, SciPy 1.18.1 and SoundFile 0.14.0. For a local build pass `-RecordingDirectory` pointing to a verified Orchestra Resources directory containing the five PCM files. The script tests the actual banks, checks the Rust targets, and writes the bundle to dist/Plugins.

See THIRD_PARTY_NOTICES.txt for the recordings and licenses, including attribution for the solo and choir collections and the adapted Taiko material.
