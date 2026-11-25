# Noctave Prism

Noctave Prism is a Windows x64 VST3 instrument from Noctave Lab. Its **256 factory sound designs** cover bass, lead, keys, pluck, pad, motion, texture, and synthesized effects. Version 1.1 adds 192 individually programmed sounds and revoices the 64 designs from the original bank. The instrument builds its eight wavetable families and every factory sound from synthesis.

## Play and edit

In the packaged Noctave Lab, find **Noctave Prism** under instruments in the Library and drag it to an instrument track. In another Windows x64 VST3 host, copy the entire **Noctave Prism.vst3** folder into a VST3 directory that host scans.

- **Factory Presets** supports category filtering, name search, and Previous/Next. The **Original**, **Dusk**, **Wide**, and **Flux** buttons next to the category load four factory editions of the selected sound. Pick an edition before editing its settings. Choosing another sound opens its Original edition.
- **Sound** contains two morphing oscillators, seven-copy stereo unison, sub and noise layers, phase bend, cross FM, ring modulation, a multimode filter, and the amp envelope. Polyphony is 20 notes.
- **Tone** handles oscillator pulse warp, sub waveshape, random phase, resonant color, filter key tracking, and pitch and filter response to the Mod Envelope.
- **Motion** contains the second ADSR, two free-running or tempo-synced LFOs, two macros, and four assignable modulation routes.
- **Space** contains stereo chorus, tempo-synced ping-pong delay, reverb with diffusion and damping, and stereo width with a separate Bass Mono crossover.

Type into a numeric field and press Enter to apply the value. The host saves the selected factory patch and its edits with the project. Version 1.1 reads the original Prism state format and retains its synth settings. The VST3 controller exposes one program per base sound plus an edition parameter.

## Build from the repository

Run the Windows packaging script from the repository root.

```powershell
./scripts/build-prism.ps1
```

The bundle is written to `dist/Plugins/Noctave Prism.vst3`. The tests render stereo phrases across 1,024 factory combinations, check harmonic limits and the Bass Mono filter, and verify both state formats.

## Design references

- The oscillator workflow uses interpolated wavetable positions, unison, and warp modes. [Xfer Serum 2 wavetable guide](https://www.xferrecords.com/manual/serum-2/docs)
- Wavetable levels limit harmonics according to note frequency. [Synthesising band limited waveforms using wavetables](https://www.musicdsp.org/en/latest/_downloads/91daec88cb0d79aeb1c21d8afd4e3199/bandlimited.pdf)
- The instrument separates the audio processor from the controller and supplies a native Win32 view. [Steinberg VST 3 API](https://steinbergmedia.github.io/vst3_dev_portal/pages/Technical%2BDocumentation/API%2BDocumentation/Index.html), [vst3-rs bindings](https://github.com/coupler-rs/vst3-rs)
