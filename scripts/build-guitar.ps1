param([switch]$SkipChecks)

$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
$previousBank = $env:NOCTAVE_GUITAR_TEST_BANK
Push-Location $workspace
try {
    python scripts/prepare-guitar-bank.py
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Guitar sample bank preparation failed' }
    $manifest = 'plugins/noctave-guitar/Cargo.toml'
    $bankSource = 'target/guitar-bank/Electric Guitar.pcm'
    $env:NOCTAVE_GUITAR_TEST_BANK = (Resolve-Path -LiteralPath $bankSource).Path
    if (-not $SkipChecks) {
        cargo test --manifest-path $manifest --locked --target-dir target/guitar --release
        if ($LASTEXITCODE -ne 0) { throw 'Noctave Guitar tests failed' }
        cargo clippy --manifest-path $manifest --locked --target-dir target/guitar --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'Noctave Guitar lint failed' }
    }
    cargo build --manifest-path $manifest --locked --target-dir target/guitar --release
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Guitar build failed' }

    $plugin = 'dist/Plugins/Noctave Guitar.vst3'
    $resources = Join-Path $plugin 'Contents/Resources'
    $binaryDirectory = Join-Path $plugin 'Contents/x86_64-win'
    New-Item -ItemType Directory -Force -Path $resources,$binaryDirectory | Out-Null
    $bankTarget = Join-Path $resources 'Electric Guitar.pcm'
    if (-not (Test-Path -LiteralPath $bankTarget -PathType Leaf) -or (Get-FileHash -LiteralPath $bankSource).Hash -ne (Get-FileHash -LiteralPath $bankTarget).Hash) {
        Copy-Item -LiteralPath $bankSource -Destination $bankTarget -Force
    }
    foreach ($resource in 'moduleinfo.json','README.md','THIRD_PARTY_NOTICES.txt') {
        Copy-Item -LiteralPath (Join-Path 'plugins/noctave-guitar' $resource) -Destination $resources -Force
    }
    Copy-Item -LiteralPath 'assets/fonts/Manrope-OFL.txt' -Destination $resources -Force
    Copy-Item -LiteralPath 'target/guitar/release/noctave_guitar.dll' -Destination (Join-Path $binaryDirectory 'Noctave Guitar.vst3') -Force
    Write-Output (Join-Path $workspace $plugin)
} finally {
    $env:NOCTAVE_GUITAR_TEST_BANK = $previousBank
    Pop-Location
}
