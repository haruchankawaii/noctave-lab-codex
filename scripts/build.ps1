param(
    [switch]$UseBuiltPlugins,
    [switch]$Archive,
    [string]$Destination
)

$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    . (Join-Path $PSScriptRoot 'asio-build-env.ps1')
    cargo test --all-targets --all-features --locked
    if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
    cargo clippy --all-targets --all-features --locked -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'Lint failed' }
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Build failed' }

    if (-not $UseBuiltPlugins) {
        foreach ($instrument in 'prism','piano','guitar','bass','ambient-keys','strings','voices','winds','percussion') {
            & (Join-Path $PSScriptRoot "build-$instrument.ps1")
        }
    }
    & (Join-Path $PSScriptRoot 'package-release.ps1') -Destination $Destination -Archive:$Archive -RefreshLocalLauncher
} finally {
    Pop-Location
}
