# Noctave Lab

Noctave Lab is a Windows digital audio workstation for recording, arranging MIDI and audio, mixing, and exporting songs.

Open **Open Noctave Lab.cmd** in a packaged distribution to launch **Noctave Lab.exe**. See the [quick start guide](docs/GETTING_STARTED.md) for portable sessions and plug-in migration, the [project guide](docs/README.md) for instruments, recording, effects, and the mixer, and the [audio separation notebook guide](notebooks/README.md) for the optional Colab workflow.

To build from source on Windows, follow the [ASIO build setup](docs/ASIO_BUILD.md) and run `scripts/build.ps1` from PowerShell. It creates a versioned portable package in `dist/releases`. Pass `-Archive` to also create a ZIP. To build the Windows setup, pass `-Installer` with Inno Setup 6.4 or later on your PATH, or specify its executable with `-InnoCompiler`. Setup and its data files are written to `dist/installers`.
