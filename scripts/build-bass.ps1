param([switch]$SkipChecks)

$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
$previousBank = $env:NOCTAVE_BASS_TEST_BANK
Push-Location $workspace
try {
    python -B scripts/prepare-bass-bank.py
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Bass sample bank preparation failed' }
    $manifest = 'plugins/noctave-bass/Cargo.toml'
    $bank = 'target/bass-bank/Electric Bass.pcm'
    $env:NOCTAVE_BASS_TEST_BANK = (Resolve-Path -LiteralPath $bank).Path
    if (-not $SkipChecks) {
        cargo test --manifest-path $manifest --locked --target-dir target/bass --release
        if ($LASTEXITCODE -ne 0) { throw 'Noctave Bass tests failed' }
        cargo clippy --manifest-path $manifest --locked --target-dir target/bass --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'Noctave Bass lint failed' }
    }
    cargo build --manifest-path $manifest --locked --target-dir target/bass --release
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Bass build failed' }

    $plugin = 'dist/Plugins/Noctave Bass.vst3'
    $resources = Join-Path $plugin 'Contents/Resources'
    $binaries = Join-Path $plugin 'Contents/x86_64-win'
    New-Item -ItemType Directory -Force -Path $resources,$binaries | Out-Null
    $bankDestination = Join-Path $resources 'Electric Bass.pcm'
    if (-not (Test-Path -LiteralPath $bankDestination -PathType Leaf) -or (Get-FileHash -LiteralPath $bank).Hash -ne (Get-FileHash -LiteralPath $bankDestination).Hash) {
        Copy-Item -LiteralPath $bank -Destination $bankDestination -Force
    }
    foreach ($resource in 'moduleinfo.json','README.md','THIRD_PARTY_NOTICES.txt') {
        Copy-Item -LiteralPath (Join-Path 'plugins/noctave-bass' $resource) -Destination $resources -Force
    }
    Copy-Item -LiteralPath 'target/bass-bank/karoryfer/license' -Destination (Join-Path $resources 'Karoryfer-CC0.txt') -Force
    Copy-Item -LiteralPath 'assets/fonts/Manrope-OFL.txt' -Destination $resources -Force
    $source = 'target/bass/release/noctave_bass.dll'
    $binary = Join-Path $binaries 'Noctave Bass.vst3'
    if (-not (Test-Path -LiteralPath $binary -PathType Leaf) -or (Get-FileHash -LiteralPath $source).Hash -ne (Get-FileHash -LiteralPath $binary).Hash) {
        Copy-Item -LiteralPath $source -Destination $binary -Force
    }
    Write-Output (Join-Path $workspace $plugin)
} finally {
    $env:NOCTAVE_BASS_TEST_BANK = $previousBank
    Pop-Location
}
