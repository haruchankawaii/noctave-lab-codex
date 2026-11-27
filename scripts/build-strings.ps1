param([switch]$SkipChecks)

$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
$testBank = $env:NOCTAVE_STRINGS_TEST_BANK
Push-Location $workspace
try {
    python -B scripts/prepare-strings-bank.py
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Strings sample bank preparation failed' }
    $manifest = 'plugins/noctave-strings/Cargo.toml'
    $target = 'target/strings'
    $bank = 'target/strings-bank/Strings.pcm'
    $env:NOCTAVE_STRINGS_TEST_BANK = (Resolve-Path -LiteralPath $bank).Path
    if (-not $SkipChecks) {
        cargo test --manifest-path $manifest --locked --target-dir $target --release -- --include-ignored
        if ($LASTEXITCODE -ne 0) { throw 'Noctave Strings tests failed' }
        cargo clippy --manifest-path $manifest --locked --target-dir $target --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'Noctave Strings lint failed' }
    }
    cargo build --manifest-path $manifest --locked --target-dir $target --release
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Strings build failed' }

    $plugin = 'dist/Plugins/Noctave Strings.vst3'
    $resources = Join-Path $plugin 'Contents/Resources'
    $binaries = Join-Path $plugin 'Contents/x86_64-win'
    New-Item -ItemType Directory -Force -Path $resources,$binaries | Out-Null
    $bankDestination = Join-Path $resources 'Strings.pcm'
    if (-not (Test-Path -LiteralPath $bankDestination -PathType Leaf) -or (Get-FileHash -LiteralPath $bank).Hash -ne (Get-FileHash -LiteralPath $bankDestination).Hash) {
        Copy-Item -LiteralPath $bank -Destination $bankDestination -Force
    }
    foreach ($resource in 'moduleinfo.json','README.md','LICENSE','THIRD_PARTY_NOTICES.txt') {
        Copy-Item -LiteralPath (Join-Path 'plugins/noctave-strings' $resource) -Destination $resources -Force
    }
    Copy-Item -LiteralPath 'assets/fonts/Manrope-OFL.txt' -Destination $resources -Force
    $cargoMetadata = cargo metadata --manifest-path $manifest --locked --offline --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'Noctave Strings dependency metadata is unavailable' }
    $licenses = Join-Path $resources 'Licenses'
    New-Item -ItemType Directory -Force -Path $licenses | Out-Null
    foreach ($dependency in ($cargoMetadata | ConvertFrom-Json).packages | Where-Object source) {
        $directory = Split-Path -Parent $dependency.manifest_path
        Get-ChildItem -LiteralPath $directory -File -Filter 'LICENSE*' | ForEach-Object {
            $label = "$($dependency.name)-$($dependency.version)-$($_.Name).txt"
            Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $licenses $label) -Force
        }
    }
    Copy-Item -LiteralPath (Join-Path $target 'release/noctave_strings.dll') -Destination (Join-Path $binaries 'Noctave Strings.vst3') -Force
    Write-Output (Join-Path $workspace $plugin)
} finally {
    $env:NOCTAVE_STRINGS_TEST_BANK = $testBank
    Pop-Location
}
