# Noctave Prism

Noctave Prism is a Windows x64 VST3 instrument from Noctave Lab. Its **256 factory presets** cover bass, lead, keys, pluck, pad, motion, texture, and synthesized effects. The instrument builds its eight wavetable families and every factory sound from synthesis.

## Play and edit

In the packaged Noctave Lab, find **Noctave Prism** under instruments in the Library and drag it to an instrument track. In another Windows x64 VST3 host, copy the entire **Noctave Prism.vst3** folder into a VST3 directory that host scans.

- **Factory Presets** supports category filtering, name search, and Previous/Next. Selecting a preset makes its entire patch available for editing.
- **Sound** contains two morphing oscillators, seven-copy stereo unison, sub and noise layers, phase bend, cross FM, ring modulation, a multimode filter, and the amp envelope. Polyphony is 20 notes.
- **Motion** contains the second ADSR, two free-running or tempo-synced LFOs, two macros, and four assignable modulation routes.
- **Space** contains stereo chorus, tempo-synced ping-pong delay, and reverb.

Type into a numeric field and press Enter to apply the value. The host saves the selected factory patch and its edits with the project. The VST3 controller exposes the factory program list and editable parameters to compatible hosts.

## Build from the repository

Run the Windows packaging script from the repository root.

```powershell
./scripts/build-prism.ps1
```

The bundle is written to `dist/Plugins/Noctave Prism.vst3`. The tests render stereo phrases from all 256 patches, check harmonic limits, and verify state recall.

## Design references

- The oscillator workflow uses interpolated wavetable positions, unison, and warp modes. [Xfer Serum 2 wavetable guide](https://www.xferrecords.com/manual/serum-2/docs)
- Wavetable levels limit harmonics according to note frequency. [Synthesising band limited waveforms using wavetables](https://www.musicdsp.org/en/latest/_downloads/91daec88cb0d79aeb1c21d8afd4e3199/bandlimited.pdf)
- The instrument separates the audio processor from the controller and supplies a native Win32 view. [Steinberg VST 3 API](https://steinbergmedia.github.io/vst3_dev_portal/pages/Technical%2BDocumentation/API%2BDocumentation/Index.html), [vst3-rs bindings](https://github.com/coupler-rs/vst3-rs)
