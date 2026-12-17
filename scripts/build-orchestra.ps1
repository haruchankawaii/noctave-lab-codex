# One bundle, one engine, five resource banks. No plug-in downloads at runtime.
param(
    [switch]$SkipChecks,
    [string]$TargetDir = 'target/orchestra/cargo',
    [string]$RecordingDirectory,
    [string]$PluginDirectory = 'dist/Plugins'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
$original = @{}
try {
    $manifest = 'plugins/noctave-orchestra/Cargo.toml'
    $source = 'plugins/noctave-orchestra'
    $bundle = Join-Path $PluginDirectory 'Noctave Orchestra.vst3/Contents'
    $resources = Join-Path $bundle 'Resources'
    $bin = Join-Path $bundle 'x86_64-win'
    $licenses = Join-Path $resources 'Licenses'
    New-Item -ItemType Directory -Force -Path $resources,$bin,$licenses | Out-Null
    $banks = [ordered]@{
        strings    = 'Strings.pcm'
        winds      = 'Winds.pcm'
        voices     = 'Voices.pcm'
        percussion = 'CinematicPercussion.pcm'
        orchestra  = 'Gallery.pcm'
    }
    $digests = @{
        strings    = '367B8F818A44CA979EC165A25665D102204E7BC1A3325CCA803D8B917387D597'
        winds      = '889EBE17091854AC3F9608296DF21A457FE13A464F3E200B3619B06C6A2EE83E'
        voices     = 'A52559C26BE541177802A5614CCF69938A4BD2F84C60E4E723579C5C78DE2382'
        percussion = '7149087D0208822061A8737AD1F3F031C093ABF7EB8B64712ADC4D94A307A74A'
        orchestra  = '6A68E3A252B5CC11EB1292363281377826B40A7ACC67979E3CC8E092FD7007DE'
    }
    foreach ($key in $banks.Keys) {
        $file = $banks[$key]
        $destination = Join-Path $resources $file
        if ($RecordingDirectory) {
            # Strict offline path, e.g. rebuilding from a previous release.
            $bank = Join-Path $RecordingDirectory $file
            if ((Get-FileHash -LiteralPath $bank).Hash -ne $digests[$key]) {
                throw "Unrecognized $file in recording directory"
            }
        } else {
            $bank = if ($key -eq 'orchestra') { "target/orchestra/$file" } else { "target/$key-bank/$file" }
            if (!(Test-Path -LiteralPath $bank -PathType Leaf) -or
                (Get-FileHash -LiteralPath $bank).Hash -ne $digests[$key]) {
                python -B -X utf8 "scripts/prepare-$key-bank.py"
                if ($LASTEXITCODE -ne 0) { throw "Could not prepare $file" }
            }
        }
        if (!(Test-Path -LiteralPath $destination -PathType Leaf) -or
            (Get-FileHash -LiteralPath $destination).Hash -ne (Get-FileHash -LiteralPath $bank).Hash) {
            Copy-Item -LiteralPath $bank -Destination $destination -Force
        }
        $testVariable = "NOCTAVE_$($key.ToUpperInvariant())_TEST_BANK"
        if ($key -eq 'orchestra') {
            $testVariable = 'NOCTAVE_ORCHESTRA_TEST_DIR'
            $destination = $resources
        }
        $original[$testVariable] = [Environment]::GetEnvironmentVariable($testVariable, 'Process')
        [Environment]::SetEnvironmentVariable($testVariable, (Resolve-Path -LiteralPath $destination).Path, 'Process')
    }
    if (!$SkipChecks) {
        $original['NOCTAVE_PRESET_FAVORITES_DIR'] = $env:NOCTAVE_PRESET_FAVORITES_DIR
        $env:NOCTAVE_PRESET_FAVORITES_DIR = Join-Path $root 'target/orchestra/test-favorites'
        cargo test --manifest-path $manifest --target-dir $TargetDir --locked --release --lib -- --include-ignored
        if ($LASTEXITCODE -ne 0) { throw 'Orchestra tests failed' }
        cargo clippy --manifest-path $manifest --target-dir $TargetDir --locked --release --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'Orchestra lint failed' }
    }
    cargo build --manifest-path $manifest --target-dir $TargetDir --locked --release --lib
    if ($LASTEXITCODE -ne 0) { throw 'Orchestra build failed' }
    $metadata = cargo metadata --offline --locked --manifest-path $manifest --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'Orchestra dependency metadata missing' }
    foreach ($dependency in ($metadata | ConvertFrom-Json).packages | Where-Object source) {
        $directory = Split-Path -Parent $dependency.manifest_path
        Get-ChildItem -LiteralPath $directory -File -Filter 'LICENSE*' | ForEach-Object {
            $label = "$($dependency.name)-$($dependency.version)-$($_.Name).txt"
            Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $licenses $label) -Force
        }
    }
    foreach ($item in 'LICENSE','README.md','moduleinfo.json','THIRD_PARTY_NOTICES.txt',
        'strings-CREDITS.txt','winds-CREDITS.txt','voices-CREDITS.txt','percussion-CREDITS.txt',
        'CC0-1.0.txt','CC-BY-4.0.txt','CC-BY-SA-4.0.txt') {
        Copy-Item -LiteralPath (Join-Path $source $item) -Destination $resources -Force
    }
    Copy-Item -LiteralPath 'assets/fonts/Manrope-OFL.txt' -Destination $resources -Force
    Copy-Item -LiteralPath "$source/art/OFL.txt" -Destination "$resources/LibreCaslonText-OFL.txt" -Force
    $map = if (!$RecordingDirectory -and (Test-Path -LiteralPath 'target/percussion-bank/percussion-bank.json')) {
        'target/percussion-bank/percussion-bank.json'
    } else {
        "$source/SAMPLE-MAP.json"
    }
    Copy-Item -LiteralPath $map -Destination "$resources/SAMPLE-MAP.json" -Force
    Copy-Item -LiteralPath 'scripts/orchestra-recordings.json'  -Destination $resources -Force
    Copy-Item -LiteralPath "$TargetDir/release/noctave_orchestra.dll" -Destination "$bin/Noctave Orchestra.vst3" -Force
    Write-Output (Resolve-Path -LiteralPath $bundle).Path
} finally {
    foreach ($variable in $original.Keys) {
        [Environment]::SetEnvironmentVariable($variable, $original[$variable], 'Process')
    }
    Pop-Location
}
