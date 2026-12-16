param([string]$PluginDirectory = 'output/Noctave-Studio/Plugins')
$ErrorActionPreference = 'Stop'
$root = Join-Path $PSScriptRoot '..'
Push-Location $root
try {
    $src = 'plugins/noctave-forge'
    cargo build --release --locked --offline --manifest-path "$src/Cargo.toml" --target-dir target/forge --lib
    if ($LASTEXITCODE -ne 0) { throw 'Forge compilation failed' }
    $bundle = Join-Path $PluginDirectory 'Noctave Forge.vst3/Contents'
    $bin = Join-Path $bundle 'x86_64-win'
    $resources = Join-Path $bundle 'Resources'
    New-Item -ItemType Directory -Path $bin,$resources -Force | Out-Null
    foreach ($name in 'moduleinfo.json','IR-SOURCES.md','README.md') {
        Copy-Item -LiteralPath "$src/$name" -Destination $resources -Force
    }
    foreach ($notice in 'RiffSmith-LICENSE.txt','nam-rs-LICENSE.txt','nam-rs-NOTICE.txt') {
        Copy-Item -LiteralPath "$src/library/$notice" -Destination $resources -Force
    }
    $dll = 'target/forge/release/noctave_forge.dll'
    $plugin = Join-Path $bin 'Noctave Forge.vst3'
    Copy-Item -LiteralPath $dll -Destination $plugin -Force
    if ((Get-FileHash -LiteralPath $dll).Hash -ne (Get-FileHash -LiteralPath $plugin).Hash) {
        throw 'VST3 verification failed'
    }
    Get-FileHash -LiteralPath $plugin
} finally {
    Pop-Location
}
