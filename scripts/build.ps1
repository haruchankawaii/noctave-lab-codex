$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    foreach ($required in 'README.md', 'notebooks/README.md', 'notebooks/Noctave_Audio_Separation_Colab.ipynb') {
        if (-not (Test-Path -LiteralPath $required -PathType Leaf)) {
            throw "Required distribution file is missing: $required"
        }
    }
    . (Join-Path $PSScriptRoot 'asio-build-env.ps1')
    cargo test --all-targets --all-features
    if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
    cargo clippy --all-targets --all-features -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'Lint failed' }
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
    & (Join-Path $PSScriptRoot 'build-prism.ps1')
    & (Join-Path $PSScriptRoot 'build-piano.ps1')
    & (Join-Path $PSScriptRoot 'build-guitar.ps1')
    & (Join-Path $PSScriptRoot 'build-bass.ps1')
    & (Join-Path $PSScriptRoot 'build-ambient-keys.ps1')
    & (Join-Path $PSScriptRoot 'build-strings.ps1')
    & (Join-Path $PSScriptRoot 'build-voices.ps1')
    & (Join-Path $PSScriptRoot 'build-winds.ps1')
    & (Join-Path $PSScriptRoot 'build-percussion.ps1')
    New-Item -ItemType Directory -Force -Path 'dist' | Out-Null
    $application = 'dist\Noctave Lab.exe'
    Copy-Item -LiteralPath 'target\release\noctave-lab.exe' -Destination $application -Force
    Copy-Item -LiteralPath 'README.md' -Destination 'dist\README.md' -Force
    Copy-Item -LiteralPath 'plugins/noctave-prism/README.md' -Destination 'dist/Noctave Prism.md' -Force
    Copy-Item -LiteralPath 'plugins/noctave-piano/README.md' -Destination 'dist/Noctave Piano.md' -Force
    Copy-Item -LiteralPath 'plugins/noctave-guitar/README.md' -Destination 'dist/Noctave Guitar.md' -Force
    Copy-Item -LiteralPath 'plugins/noctave-bass/README.md' -Destination 'dist/Noctave Bass.md' -Force
    Copy-Item -LiteralPath 'plugins/noctave-ambient-keys/README.md' -Destination 'dist/Noctave Ambient Keys.md' -Force
    Copy-Item -LiteralPath 'plugins/noctave-strings/README.md' -Destination 'dist/Noctave Strings.md' -Force
    Copy-Item -LiteralPath 'plugins/noctave-voices/README.md' -Destination 'dist/Noctave Voices.md' -Force
    Copy-Item -LiteralPath 'plugins/noctave-winds/README.md' -Destination 'dist/Noctave Winds.md' -Force
    Copy-Item -LiteralPath 'plugins/noctave-percussion/README.md' -Destination 'dist/Noctave Cinematic Percussion.md' -Force
    Copy-Item -LiteralPath 'scripts\launch.cmd' -Destination 'dist\Open Noctave Lab.cmd' -Force
    if (Test-Path -LiteralPath 'dist\Open DAW.cmd' -PathType Leaf) {
        Copy-Item -LiteralPath 'scripts\launch.cmd' -Destination 'dist\Open DAW.cmd' -Force
    }
    New-Item -ItemType Directory -Force -Path 'dist\docs' | Out-Null
    $questionnaire = 'KUESIONER_PREFERENSI_DAW.md'
    $oldPackagedCopy = Join-Path 'dist/docs' $questionnaire
    if (Test-Path -LiteralPath $oldPackagedCopy -PathType Leaf) {
        Remove-Item -LiteralPath $oldPackagedCopy
    }
    Get-ChildItem -LiteralPath 'docs' | Where-Object Name -ne $questionnaire | ForEach-Object {
        Copy-Item -LiteralPath $_.FullName -Destination 'dist\docs' -Recurse -Force
    }
    New-Item -ItemType Directory -Force -Path 'dist\licenses' | Out-Null
    Copy-Item -LiteralPath 'vendor\vst3-host\LICENSE' -Destination 'dist\licenses\vst3-host.txt' -Force
    Copy-Item -LiteralPath 'vendor\cpal\LICENSE' -Destination 'dist\licenses\cpal.txt' -Force
    Copy-Item -LiteralPath 'vendor\asio-sys\LICENSE' -Destination 'dist\licenses\asio-sys.txt' -Force
    Copy-Item -LiteralPath 'assets\fonts\Manrope-OFL.txt' -Destination 'dist\licenses\Manrope-OFL.txt' -Force
    Copy-Item -LiteralPath 'assets\fonts\JetBrainsMono-OFL.txt' -Destination 'dist\licenses\JetBrainsMono-OFL.txt' -Force
    # Package only the separator's production sources: runtime, checkpoints,
    # Python bytecode and private audio stay outside the application package.
    $separatorFiles = @(
        'engine.py',
        'spatial.py',
        'setup.py',
        'setup.ps1',
        'requirements.txt',
        'README.md',
        'models\__init__.py',
        'models\LICENSE',
        'models\bs_roformer\__init__.py',
        'models\bs_roformer\bs_roformer.py',
        'models\bs_roformer\attend.py'
    )
    foreach ($relativePath in $separatorFiles) {
        $sourcePath = Join-Path 'scripts\separation' $relativePath
        $destinationPath = Join-Path 'dist\scripts\separation' $relativePath
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $destinationPath) | Out-Null
        Copy-Item -LiteralPath $sourcePath -Destination $destinationPath -Force
    }
    New-Item -ItemType Directory -Force -Path 'dist\notebooks' | Out-Null
    Copy-Item -LiteralPath 'notebooks\Noctave_Audio_Separation_Colab.ipynb' -Destination 'dist\notebooks\Noctave_Audio_Separation_Colab.ipynb' -Force
    Copy-Item -LiteralPath 'notebooks\README.md' -Destination 'dist\notebooks\README.md' -Force
    $transcriptionFiles = @('engine.py', 'assets.py', 'piano.py', 'sustained.py', 'vocal.py', 'setup.py', 'setup.ps1', 'requirements.txt', 'README.md')
    New-Item -ItemType Directory -Force -Path 'dist\scripts\transcription' | Out-Null
    foreach ($transcriptionFile in $transcriptionFiles) {
        Copy-Item -LiteralPath (Join-Path 'scripts\transcription' $transcriptionFile) -Destination (Join-Path 'dist\scripts\transcription' $transcriptionFile) -Force
    }
    Write-Output (Join-Path (Get-Location) $application)
} finally {
    Pop-Location
}
