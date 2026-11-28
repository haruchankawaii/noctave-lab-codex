param(
    [Parameter(Mandatory)]
    [string]$Payload,
    [string]$Compiler = 'ISCC.exe',
    [string]$Destination
)

$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
$version = [regex]::Match((Get-Content -Raw -LiteralPath (Join-Path $workspace 'Cargo.toml')), '(?m)^version = "([^"]+)"').Groups[1].Value
$payloadRoot = (Resolve-Path -LiteralPath $Payload).Path
$application = Join-Path $payloadRoot 'Noctave Lab.exe'
if (-not $version -or ((& $application --version | Out-String).Trim() -ne "Noctave Lab $version")) {
    throw "The installer requires a packaged Noctave Lab $version executable"
}

$hashes = @{}
foreach ($line in Get-Content -LiteralPath (Join-Path $payloadRoot 'SHA256SUMS.txt')) {
    if ($line -notmatch '^([a-f0-9]{64})  (.+)$' -or $hashes.ContainsKey($Matches[2])) {
        throw "Unexpected installer payload checksum entry: $line"
    }
    $hashes[$Matches[2]] = $Matches[1]
}
foreach ($file in Get-ChildItem -LiteralPath $payloadRoot -File -Recurse -Force) {
    $relative = $file.FullName.Substring($payloadRoot.Length + 1).Replace('\', '/')
    if ($relative -eq 'SHA256SUMS.txt') { continue }
    if (-not $hashes.ContainsKey($relative) -or
        (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash -ne $hashes[$relative]) {
        throw "Unexpected installer payload file: $relative"
    }
    $hashes.Remove($relative)
}
if ($hashes.Count -or -not (Test-Path -LiteralPath (Join-Path $payloadRoot 'Plugins') -PathType Container)) {
    throw 'The installer payload is incomplete'
}

if (-not $Destination) { $Destination = Join-Path $workspace "dist/installers/$version" }
$outputRoot = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
if (Test-Path -LiteralPath $outputRoot) { throw "Installer output already exists: $outputRoot" }
$iscc = (Get-Command $Compiler -CommandType Application).Source
$script = Join-Path $PSScriptRoot 'installer/Noctave-Lab.iss'
& $iscc "/DAppVersion=$version" "/DPayloadRoot=$payloadRoot" "/DOutputRoot=$outputRoot" $script
if ($LASTEXITCODE -ne 0) { throw "Installer compilation failed ($LASTEXITCODE)" }

$prefix = "Noctave-Lab-$version-Windows-x64-Setup"
$assets = @(Get-ChildItem -LiteralPath $outputRoot -File | Where-Object {
    $_.Name -eq "$prefix.exe" -or $_.Name -match ('^' + [regex]::Escape($prefix) + '-[\d-]+\.bin$')
} | Sort-Object Name)
if ($assets.Count -lt 2 -or -not (Test-Path -LiteralPath (Join-Path $outputRoot "$prefix.exe") -PathType Leaf) -or
    ($assets | Where-Object Length -ge 2GB)) {
    throw 'Expected a setup executable and uploadable installer slices'
}
$checksums = foreach ($asset in $assets) {
    '{0}  {1}' -f (Get-FileHash -LiteralPath $asset.FullName -Algorithm SHA256).Hash.ToLowerInvariant(), $asset.Name
}
Set-Content -LiteralPath (Join-Path $outputRoot 'SHA256SUMS.txt') -Value $checksums -Encoding ascii
Write-Output $outputRoot
