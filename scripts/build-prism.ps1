param([switch]$SkipChecks)

$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
Push-Location $workspace
try {
    $manifest = 'plugins/noctave-prism/Cargo.toml'
    if (-not $SkipChecks) {
        cargo test --manifest-path $manifest --locked --target-dir target/prism --release
        if ($LASTEXITCODE -ne 0) { throw 'Noctave Prism tests failed' }
        cargo clippy --manifest-path $manifest --locked --target-dir target/prism --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'Noctave Prism lint failed' }
    }
    cargo build --manifest-path $manifest --locked --target-dir target/prism --release
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Prism build failed' }

    $plugin = 'dist/Plugins/Noctave Prism.vst3'
    $resources = Join-Path $plugin 'Contents/Resources'
    $binaryDirectory = Join-Path $plugin 'Contents/x86_64-win'
    New-Item -ItemType Directory -Force -Path $resources,$binaryDirectory | Out-Null
    $source = 'target/prism/release/noctave_prism.dll'
    $binary = Join-Path $binaryDirectory 'Noctave Prism.vst3'
    if (-not (Test-Path -LiteralPath $binary) -or (Get-FileHash -LiteralPath $source).Hash -ne (Get-FileHash -LiteralPath $binary).Hash) {
        Copy-Item -LiteralPath $source -Destination $binary -Force
    }
    Copy-Item -LiteralPath 'plugins/noctave-prism/moduleinfo.json' -Destination $resources -Force
    Copy-Item -LiteralPath 'plugins/noctave-prism/THIRD_PARTY_NOTICES.txt' -Destination $resources -Force
    Copy-Item -LiteralPath 'assets/fonts/Manrope-OFL.txt' -Destination $resources -Force
    Write-Output (Join-Path $workspace $plugin)
} finally {
    Pop-Location
}
