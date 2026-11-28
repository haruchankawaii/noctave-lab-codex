# Noctave Cinematic Percussion

Noctave Cinematic Percussion is a Windows x64 VST3 with 109 factory presets built from 343 acoustic takes. It covers concert timpani, gran cassa, snare and tenor drums, taiko, suspended cymbals and piatti, wind gong and tam-tams, bowed metal, woodblocks, frame drum, and chimes.

Add a MIDI track in Noctave Lab and select **Noctave Cinematic Percussion**. **Studio Orchestra Kit** is the general-purpose layout. **Concert Timpani**, **Deep Taiko**, **Dark Cymbal Swell**, and **Post-Rock Crescendo** are individual starting points. The preset browser supports search, categories, and saved favorites. Numeric controls accept typed values.

## Playing

- **Solo / Layered** plays Sound A across the keyboard. Timpani follows the pitch of incoming MIDI notes. The main recorded strike range is MIDI 38–57, with neighboring notes transposed. A kit assigns Sound A by key. **Layer B Mix** adds the selected Sound B to new notes in either mode, with separate tuning up to an octave.
- Velocity chooses the recorded dynamic and shapes the strike level. Round-robin recordings alternate where a layer contains multiple takes. **Repeat Rate** controls rolls built from repeated strikes, including taiko and tenor drums. Timpani, gran cassa, concert snare, suspended cymbal, and tambourine also have recorded rolls. MIDI CC1 changes held-roll dynamics.
- **Swell Time** chooses among three recorded lengths for suspended cymbals and two for gran cassa. For a roll-based swell it sets the envelope time. A recorded swell follows the timing of its performance.
- **Ring Out** plays the recorded tail. **Key Release** fades on note-off using **Release**, and CC64 can extend the hold. **Damped** shortens a strike and chokes the preceding cymbal on the same MIDI channel. **Alternate** selects a second articulation where available, including bowed tam-tams. **Reverse** plays the start of the recording backward.
- MIDI keys **12–18** latch Auto, Strike, Alternate, Roll, Swell, Damped, or Reverse, respectively. **Auto** restores each kit key's default articulation. CC11 controls expression, and pitch bend defaults to ±2 semitones.

## Kit maps

- **Orchestra Kit** uses 36 for gran cassa, 38 for snare, 41–42 for tenor toms, 43 for snare roll, 46–47 for bass drum roll and swell, and 48–59 for pitched timpani. Use 60–61 for piatti and damped piatti, 62–65 for suspended cymbal, 66–67 for tam-tam and gong, and 68–74 for metals and accents.
- **Taiko Kit** puts the main drums on 36–39 and high drums on 41–44. Use 45–46 for sticks, 48–51 for rolls, 53 for a swell, and 55–58 for low drum accents. MIDI 60 repeats the first taiko.
- **Cinematic Kit** uses 36–42 for low drums and taiko, 43–44 for roll and swell, 45–52 for impacts and metals, and 53–55 for transitions. MIDI 60 repeats the deep bass drum.
- **Metals Kit** uses 36–47 for cymbals, 48–53 for the gong and tam-tams, 54–59 for anvil, brake drum and chimes, and 60 for piatti.
- **Hand Percussion** uses 36–43 for frame drum, wood, tambourine and ocean drum, and 44–46 for sidestick and chimes. MIDI 60 repeats open frame drum.

## Building

Run `scripts/build-percussion.ps1` from the source root on Windows. The bank builder uses Python 3.11 or later with NumPy, SciPy, and SoundFile, and curl for the pinned downloads. The cache is in `target/percussion-bank`. The complete VST3 bundle goes to `dist/Plugins` and contains the recording manifest.

## License

The plug-in code and its build scripts are available under [MIT](LICENSE). The recordings allow commercial use. Versilian recordings are CC0. The adapted Taiko audio uses CC BY-SA 4.0 with attribution. The University of Iowa permits use of its Musical Instrument Samples for any project. See the [recording credits, attribution text, and license links](THIRD_PARTY_NOTICES.txt).
