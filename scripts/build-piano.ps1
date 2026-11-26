param([switch]$SkipChecks)

$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
$previousBank = $env:NOCTAVE_PIANO_TEST_BANK
Push-Location $workspace
try {
    python scripts/prepare-piano-bank.py
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Piano sample bank preparation failed' }
    $manifest = 'plugins/noctave-piano/Cargo.toml'
    $env:NOCTAVE_PIANO_TEST_BANK = (Resolve-Path -LiteralPath 'target/piano-bank/Concert Grand.pcm').Path
    if (-not $SkipChecks) {
        cargo test --manifest-path $manifest --locked --target-dir target/piano --release
        if ($LASTEXITCODE -ne 0) { throw 'Noctave Piano tests failed' }
        cargo clippy --manifest-path $manifest --locked --target-dir target/piano --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'Noctave Piano lint failed' }
    }
    cargo build --manifest-path $manifest --locked --target-dir target/piano --release
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Piano build failed' }

    $plugin = 'dist/Plugins/Noctave Piano.vst3'
    $resources = Join-Path $plugin 'Contents/Resources'
    $binaryDirectory = Join-Path $plugin 'Contents/x86_64-win'
    New-Item -ItemType Directory -Force -Path $resources,$binaryDirectory | Out-Null
    $bankSource = 'target/piano-bank/Concert Grand.pcm'
    $bankTarget = Join-Path $resources 'Concert Grand.pcm'
    if (-not (Test-Path -LiteralPath $bankTarget -PathType Leaf) -or (Get-FileHash -LiteralPath $bankSource).Hash -ne (Get-FileHash -LiteralPath $bankTarget).Hash) {
        Copy-Item -LiteralPath $bankSource -Destination $bankTarget -Force
    }
    foreach ($resource in 'moduleinfo.json','README.md','THIRD_PARTY_NOTICES.txt') {
        Copy-Item -LiteralPath (Join-Path 'plugins/noctave-piano' $resource) -Destination $resources -Force
    }
    Copy-Item -LiteralPath 'target/piano-bank/Salamander-License.txt' -Destination $resources -Force
    Copy-Item -LiteralPath 'assets/fonts/Manrope-OFL.txt' -Destination $resources -Force
    $source = 'target/piano/release/noctave_piano.dll'
    $binary = Join-Path $binaryDirectory 'Noctave Piano.vst3'
    if (-not (Test-Path -LiteralPath $binary) -or (Get-FileHash -LiteralPath $source).Hash -ne (Get-FileHash -LiteralPath $binary).Hash) {
        Copy-Item -LiteralPath $source -Destination $binary -Force
    }
    Write-Output (Join-Path $workspace $plugin)
} finally {
    $env:NOCTAVE_PIANO_TEST_BANK = $previousBank
    Pop-Location
}
