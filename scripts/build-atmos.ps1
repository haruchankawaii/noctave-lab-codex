param([switch]$SkipChecks)

$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
$testBank = $env:NOCTAVE_ATMOS_TEST_BANK
Push-Location $workspace
try {
    python -B scripts/prepare-atmos-bank.py
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Atmos sample bank preparation failed' }
    $manifest = 'plugins/noctave-atmos/Cargo.toml'
    $target = 'target/atmos'
    $bank = 'target/atmos-bank/Atmos.pcm'
    $env:NOCTAVE_ATMOS_TEST_BANK = (Resolve-Path -LiteralPath $bank).Path
    if (-not $SkipChecks) {
        cargo test --manifest-path $manifest --locked --target-dir $target --release -- --include-ignored
        if ($LASTEXITCODE -ne 0) { throw 'Noctave Atmos tests failed' }
        cargo clippy --manifest-path $manifest --locked --target-dir $target --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'Noctave Atmos lint failed' }
    }
    cargo build --manifest-path $manifest --locked --target-dir $target --release
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Atmos build failed' }

    $plugin = 'dist/Plugins/Noctave Atmos.vst3'
    $resources = Join-Path $plugin 'Contents/Resources'
    $binaries = Join-Path $plugin 'Contents/x86_64-win'
    New-Item -ItemType Directory -Force -Path $resources,$binaries | Out-Null
    $bankDestination = Join-Path $resources 'Atmos.pcm'
    if (-not (Test-Path -LiteralPath $bankDestination -PathType Leaf) -or (Get-FileHash -LiteralPath $bank).Hash -ne (Get-FileHash -LiteralPath $bankDestination).Hash) {
        Copy-Item -LiteralPath $bank -Destination $bankDestination -Force
    }
    foreach ($resource in 'moduleinfo.json','README.md','LICENSE','THIRD_PARTY_NOTICES.txt','CC0-1.0.txt') {
        Copy-Item -LiteralPath (Join-Path 'plugins/noctave-atmos' $resource) -Destination $resources -Force
    }
    Copy-Item -LiteralPath 'target/atmos-bank/atmos-bank.json' -Destination (Join-Path $resources 'SAMPLE-MAP.json') -Force
    Copy-Item -LiteralPath 'assets/fonts/Manrope-OFL.txt' -Destination $resources -Force
    $cargoMetadata = cargo metadata --manifest-path $manifest --locked --offline --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Atmos dependency metadata is unavailable' }
    $licenses = Join-Path $resources 'Licenses'
    New-Item -ItemType Directory -Force -Path $licenses | Out-Null
    foreach ($dependency in ($cargoMetadata | ConvertFrom-Json).packages | Where-Object source) {
        $directory = Split-Path -Parent $dependency.manifest_path
        Get-ChildItem -LiteralPath $directory -File -Filter 'LICENSE*' | ForEach-Object {
            $label = "$($dependency.name)-$($dependency.version)-$($_.Name).txt"
            Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $licenses $label) -Force
        }
    }
    Copy-Item -LiteralPath (Join-Path $target 'release/noctave_atmos.dll') -Destination (Join-Path $binaries 'Noctave Atmos.vst3') -Force
    Write-Output (Join-Path $workspace $plugin)
} finally {
    $env:NOCTAVE_ATMOS_TEST_BANK = $testBank
    Pop-Location
}
