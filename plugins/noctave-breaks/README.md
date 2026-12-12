# Noctave Breaks 1.0

Install the whole Noctave Breaks.vst3 folder in the Windows VST3 folder.
Scan instruments and add to a MIDI track. No other plugin or network needed.

## Performance

Hold the Loop button or MIDI 60 to cycle from the selected start bar. Release
to stop. The screen shows source BPM. The loop starts at note-on, so place
the note on the intended beat. Set Order for playback or hold MIDI 61 through
65 to force Flip, Chop, Ratchet, Backspin or Fracture. MIDI 24 through 27
starts playback at bars 1 through 4, wrapping for shorter loops.
One loop can play with four additional one-shot slices. MIDI 36 through 51
trigger the 16 pads. MIDI 72 through 87 play those slices in reverse.
Each pad label identifies the bar and beat.subdivision in the source.
Pads select strong sixteenths across the whole loop, sorted by time.
CC1 controls echo and CC11 expression. Pitch bend spans two semitones.

## Timing

Host matches project BPM by changing playback speed and pitch together.
Sliced follows host tempo while retriggering each sixteenth at its original
speed. It can shorten tails or leave gaps at large tempo changes. Original
uses the source BPM. Without host tempo the source BPM is the fallback.
Speed scales the clock. Tune affects pitch within each step. Gate shortens
the audible step. Swing delays alternating steps. Repeat subdivides a step.
Try a project tempo close to the source tempo for the cleanest sound.

## Bank

16 original programmed arrangements made from recorded drum hits, followed
by 54 distinct Dead Robot loop excerpts. Tops are percussion layers for
combining with a kick and snare. The bank uses up to four bars per loop.
See SAMPLE-MAP.json for original file names and zero-based pad steps.

Run scripts/build-breaks.ps1 with Rust, Python 3.11+, numpy, scipy, soundfile
and curl.exe. The bank builder validates pinned archive ranges, ZIP entry CRCs
and sample hashes. Rebuilding uses scripts/pulse_recordings.py and
scripts/pulse_electronic.py for source locations and download helpers.
