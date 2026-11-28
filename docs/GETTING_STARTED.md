# Noctave Lab

Open **Open Noctave Lab.cmd** from this folder on Windows x64. The application, **Plugins** folder, and scripts should stay together. Keep project folders and their **assets** folders together when moving a session. Use **Save As** to copy a project with its audio assets.

- Select a playback device in **Audio Settings**. Add a MIDI track, then drag an instrument from **Library → Instruments** onto it.
- Import WAV or MP3 audio into an audio track. Use **File → Export Audio** for a WAV or FLAC mix.
- If a newer autosave is available, **Open** offers to recover it or use the last manual save. To keep recovered edits, save the session.
- When a saved VST3 path has changed, Noctave Lab looks for the installed processor by class ID. Use **Scan VST3** after installing or moving a third-party plug-in.
- The sampled Noctave Guitar and Noctave Bass replace the earlier synthesized instruments. When a session used an old instrument, the sampled version loads its default preset. MIDI, clip edits, and the effects chain stay with the track.

Open a plug-in's README in its **Contents/Resources** folder for controls and sample credits. The included licenses apply to the respective components and recordings.

Local stem separation and audio-to-MIDI use optional Python packages and model files. Their setup guides are in **scripts/separation** and **scripts/transcription**. The **notebooks** folder includes instructions for separation in Google Colab.
