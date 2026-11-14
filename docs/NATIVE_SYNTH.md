# Noctave Synth

Version 0.11.0 adds a built-in polyphonic instrument. It plays ordinary MIDI,
Harmony/Bass alternatives, interpreted Raw Ideas, the on-screen piano and the
computer or MIDI keyboard. A VST3 installation is optional for these sounds.

## Play and edit

1. In **Browser → Instruments**, click **＋ Noctave Synth**. The selected MIDI
   track receives the synth; selecting an audio track or empty space creates a
   new MIDI track. **Instrument → Load Noctave Synth** also loads an empty MIDI
   track. Replacing an existing instrument is one Undo transaction.
2. Choose a preset, then play or import MIDI. For Harmony/Bass/Idea audition,
   choose this track in the preview instrument selector. Applying an alternative
   copies its instrument settings while preserving the source track and MIDI.
3. Open **Instrument** to adjust two waveform/morph oscillators, transpose,
   detune, sub/noise, filter, amp/mod envelopes, LFO and four modulation routes.
   Drag a knob up/right, hold Shift for precision, double-click to reset, or type
   an exact value. Scroll the editor to reach the remaining controls.
4. **Save preset / Import preset** exchange validated JSON settings. Projects
   retain every setting, including custom edits. A preset label never overrides
   saved parameters. Changing a control invalidates its rendered cache; the
   native DSP revision is also part of the cache fingerprint.
5. **Freeze instrument** renders MIDI before track effects; mixer/effects remain
   live. Unfreeze returns to editable MIDI. WAV export includes synth release
   and effects tails, using the same native engine as playback.

## Sound engine

The instrument has 32 fixed polyphonic voices. Oscillator A/B each morph through
Sine → Triangle → Saw → Square → Sine. Harmonic-limited wavetable mipmaps reduce
oscillator aliasing as pitch rises; sub is a sine one octave below the MIDI note.
The waveforms share fundamental phase so morphing does not cancel the note's
fundamental. Saw uses a descending ramp, also reflected in its waveform drawing.
Noise and oscillator phases are deterministic for repeatable fresh offline
renders. The filter is a resonant low-pass; key tracking and the modulation
envelope move cutoff in octaves. Amp and modulation have independent ADSR stages.

Four bipolar routes map LFO, modulation envelope, velocity or modulation wheel
to pitch, cutoff, oscillator morph, amplitude or pan. Full-depth scales are
12 semitones, four cutoff octaves, a complete morph, 80% amplitude or full pan.
MIDI sustain, mod wheel, volume, expression, reset/all-notes-off and ±2-semitone
pitch bend are supported. Identified sequence/live voices do not release each
other merely because they share a pitch. Voice stealing uses a short fade.

Preset choices: Init, Clean Bass, Warm Keys, Modern Pluck, Neon Lead, Dream Pad,
Octave Shimmer (post rock), Djent Sub (modern metal), Glass Bell and Cloud Pad
(shoegaze). These are original synth patches; they do not simulate an acoustic
instrument. Noctave Drums provides a separate synthesized kit from version 0.12.0.
Rhythm-generated MIDI can also be auditioned with this synth as pitched notes;
use Noctave Drums or a drum VST3 for drum-kit sounds.

The render function allocates no memory and takes no locks. Shared tables are
constructed when loading the instrument on the render worker. Native synthesis
adds zero algorithmic buffering latency; hardware and the host queues still
contribute to live delay. Playback and offline rendering use the same
bandlimited engine at the chosen sample rate. Dedicated Draft/HQ export choices
remain a separate planned feature.

Waveform/envelope drawings and the illustrative filter contour describe saved
controls, not live signal measurements or a measured filter transfer function.
High resonance, many simultaneous voices or deep modulation can add distortion;
the final synth output uses bounded soft saturation. There is no user wavetable
import, unison stack or procedural drum voice in this release.

## Idea analysis compatibility

Idea uses detector version 3 (vocal rumble range); Rhythm remains version 2. Centered channel-energy analysis
avoids stereo cancellation even when a DC offset dominates a quiet recording.
Rhythm removes constant DC before onset and spectral measurements.

Historical evidence, corrections and locks remain saved. Old analyses require
**Analyze** (or **Re-analyze hits** in Rhythm) before generating new alternatives. Previous Kick/Snare/Hat
calibration examples retain their original detector provenance and need
recalibration (four examples per class) for version 2 classification. New
analysis does not silently transfer old hit indices to different detections.

Regression fixtures vary sample rate, gain, noise, constant DC and stereo
polarity. They verify these specific defects; broad microphone/voice-corpus
quality and polyphonic separation remain unfinished.
