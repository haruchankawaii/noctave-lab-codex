param(
    [string]$Application = 'target/release/noctave-lab.exe',
    [string]$BundleDirectory = 'dist/Plugins',
    [string]$Destination,
    [switch]$Archive,
    [switch]$RefreshLocalLauncher
)

$ErrorActionPreference = 'Stop'
$workspace = Split-Path -Parent $PSScriptRoot
$staging = $null
Push-Location $workspace
try {
    $applicationPath = (Resolve-Path -LiteralPath $Application).Path
    $plugins = (Resolve-Path -LiteralPath $BundleDirectory).Path
    $version = [regex]::Match((Get-Content -Raw -LiteralPath 'Cargo.toml'), '(?m)^version = "([^"]+)"').Groups[1].Value
    if (-not $version -or ((& $applicationPath --version | Out-String).Trim() -ne "Noctave Lab $version")) {
        throw "The executable does not report Noctave Lab $version"
    }
    if (-not $Destination) {
        $Destination = Join-Path 'dist/releases' "Noctave Lab $version - Windows x64"
        if (Test-Path -LiteralPath $Destination) {
            $Destination += ' - ' + (Get-Date -Format 'yyyyMMdd-HHmmss')
        }
    }
    $destinationPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
    if ((Test-Path -LiteralPath $destinationPath) -or ($Archive -and (Test-Path -LiteralPath "$destinationPath.zip"))) {
        throw "Release destination already exists: $destinationPath"
    }
    $parent = Split-Path -Parent $destinationPath
    New-Item -ItemType Directory -Force -Path $parent | Out-Null
    $staging = Join-Path $parent ('.noctave-release-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $staging | Out-Null

    function Copy-ReleaseFile([string]$Source, [string]$RelativePath) {
        $targetFile = Join-Path $staging $RelativePath
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $targetFile) | Out-Null
        if ([IO.Path]::GetExtension($Source) -ne '.pcm') {
            Copy-Item -LiteralPath $Source -Destination $targetFile
            return
        }

        # Copy banks in chunks so compressed destinations can grow on disk as data is written.
        $sourceStream = [IO.File]::OpenRead((Resolve-Path -LiteralPath $Source).Path)
        try {
            $targetStream = [IO.File]::Open($targetFile, 'CreateNew', 'Write')
            try {
                $sourceStream.CopyTo($targetStream, 1MB)
            } finally {
                $targetStream.Dispose()
            }
        } finally {
            $sourceStream.Dispose()
        }
    }

    $adapter = Join-Path (Split-Path -Parent $applicationPath) 'noctave-mcp.exe'
    Copy-ReleaseFile $applicationPath 'Noctave Lab.exe'
    Copy-ReleaseFile $adapter 'noctave-mcp.exe'
    Copy-ReleaseFile 'scripts/launch-mcp.cmd' 'Open Noctave Lab MCP.cmd'
    Copy-ReleaseFile 'scripts/launch-isolated.cmd' 'Open Noctave Lab Isolated.cmd'
    Copy-ReleaseFile 'docs/MCP.md' 'MCP.md'
    Copy-ReleaseFile 'docs/STUDIO.md' 'STUDIO.md'
    Copy-ReleaseFile 'scripts/launch.cmd' 'Open Noctave Lab.cmd'
    Copy-ReleaseFile 'docs/GETTING_STARTED.md' 'README.md'

    $bundles = [ordered]@{
        'Noctave Forge'                = @('forge', $null)
        'Noctave Prism'                = @('prism', $null)
        'Noctave Piano'                = @('piano', 'Concert Grand.pcm')
        'Noctave Guitar'               = @('guitar', 'Electric Guitar.pcm')
        'Noctave Bass'                 = @('bass', 'Electric Bass.pcm')
        'Noctave Ambient Keys'         = @('ambient-keys', 'Ambient Keys.pcm')
        'Noctave Orchestra'           = @('orchestra', 'Gallery.pcm')
        'Noctave Atmos'                = @('atmos', 'Atmos.pcm')
        'Noctave Breaks'                = @('breaks', 'Breaks.pcm')
        'Noctave Pulse'                = @('pulse', 'Pulse.pcm')
    }
    foreach ($name in $bundles.Keys) {
        $slug, $bank = $bundles[$name]
        $source = Join-Path $plugins "$name.vst3/Contents"
        $target = "Plugins/$name.vst3/Contents"
        $resource = Join-Path $source 'Resources'
        $installed = Get-Content -Raw -LiteralPath (Join-Path $resource 'moduleinfo.json') | ConvertFrom-Json
        $expected = Get-Content -Raw -LiteralPath "plugins/noctave-$slug/moduleinfo.json" | ConvertFrom-Json
        $actualId = ($installed.Classes | Where-Object Category -eq 'Audio Module Class').CID
        $expectedId = ($expected.Classes | Where-Object Category -eq 'Audio Module Class').CID
        if ($expectedId -ne $actualId) { throw "Unexpected VST3 class for $name" }
        Copy-ReleaseFile (Join-Path $source "x86_64-win/$name.vst3") "$target/x86_64-win/$name.vst3"
        if ($slug -eq 'orchestra') {
            foreach ($part in 'Strings.pcm','Winds.pcm','CinematicPercussion.pcm','Voices.pcm','orchestra-recordings.json') {
                Copy-ReleaseFile (Join-Path $resource $part) "$target/Resources/$part"
            }
        }
        if ($slug -eq 'forge') {
            foreach ($name in 'IR-SOURCES.md','README.md') {
                Copy-ReleaseFile "plugins/noctave-forge/$name" "$target/Resources/$name"
            }
            foreach ($notice in 'RiffSmith-LICENSE.txt','nam-rs-LICENSE.txt','nam-rs-NOTICE.txt') {
                Copy-ReleaseFile "plugins/noctave-forge/library/$notice" "$target/Resources/$notice"
            }
        }
        if ($bank) {
            Copy-ReleaseFile (Join-Path $resource $bank) "$target/Resources/$bank"
        }
        foreach ($file in 'moduleinfo.json','LICENSE','SAMPLE-MAP.json') {
            $path = Join-Path $resource $file
            if (Test-Path -LiteralPath $path -PathType Leaf) {
                Copy-ReleaseFile $path "$target/Resources/$file"
            }
        }
        Copy-ReleaseFile "plugins/noctave-$slug/README.md" "$target/Resources/README.md"
        Get-ChildItem -LiteralPath $resource -File -Filter '*.txt' | ForEach-Object {
            Copy-ReleaseFile $_.FullName "$target/Resources/$($_.Name)"
        }
        $dependencyLicenses = Join-Path $resource 'Licenses'
        if (Test-Path -LiteralPath $dependencyLicenses -PathType Container) {
            Get-ChildItem -LiteralPath $dependencyLicenses -File -Filter '*.txt' | ForEach-Object {
                Copy-ReleaseFile $_.FullName "$target/Resources/Licenses/$($_.Name)"
            }
        }
    }

    Copy-ReleaseFile 'vendor/vst3-host/LICENSE' 'licenses/vst3-host.txt'
    Copy-ReleaseFile 'vendor/cpal/LICENSE' 'licenses/cpal.txt'
    Copy-ReleaseFile 'vendor/asio-sys/LICENSE' 'licenses/asio-sys.txt'
    Copy-ReleaseFile 'assets/fonts/Manrope-OFL.txt' 'licenses/Manrope-OFL.txt'
    Copy-ReleaseFile 'assets/fonts/JetBrainsMono-OFL.txt' 'licenses/JetBrainsMono-OFL.txt'
    $separator = @('engine.py','spatial.py','setup.py','setup.ps1','requirements.txt','README.md',
        'models/__init__.py','models/LICENSE','models/bs_roformer/__init__.py',
        'models/bs_roformer/bs_roformer.py','models/bs_roformer/attend.py')
    foreach ($file in $separator) { Copy-ReleaseFile "scripts/separation/$file" "scripts/separation/$file" }
    foreach ($file in 'engine.py','assets.py','piano.py','sustained.py','vocal.py','setup.py','setup.ps1','requirements.txt','README.md') {
        Copy-ReleaseFile "scripts/transcription/$file" "scripts/transcription/$file"
    }
    foreach ($file in 'Noctave_Audio_Separation_Colab.ipynb','README.md') {
        Copy-ReleaseFile "notebooks/$file" "notebooks/$file"
    }

    $checksums = Get-ChildItem -LiteralPath $staging -File -Recurse | Sort-Object FullName | ForEach-Object {
        $relative = $_.FullName.Substring($staging.Length + 1).Replace('\', '/')
        '{0}  {1}' -f (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant(), $relative
    }
    Set-Content -LiteralPath (Join-Path $staging 'SHA256SUMS.txt') -Value $checksums -Encoding ascii
    if ((Split-Path -Parent (Resolve-Path -LiteralPath $staging).Path) -ne $parent) {
        throw 'The staging folder must be next to the intended release directory'
    }
    [IO.Directory]::Move($staging, $destinationPath)
    if ($Archive) {
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $stagedArchive = "$staging.zip"
        try {
            [System.IO.Compression.ZipFile]::CreateFromDirectory($destinationPath, $stagedArchive)
            [IO.File]::Move($stagedArchive, "$destinationPath.zip")
        } finally {
            if (Test-Path -LiteralPath $stagedArchive -PathType Leaf) {
                Remove-Item -LiteralPath $stagedArchive -ErrorAction Continue
            }
        }
    }
    if ($RefreshLocalLauncher) {
        Copy-Item -LiteralPath $applicationPath -Destination 'dist/Noctave Lab.exe' -Force
        Copy-Item -LiteralPath 'scripts/launch.cmd' -Destination 'dist/Open Noctave Lab.cmd' -Force
        Copy-Item -LiteralPath $adapter -Destination 'dist/noctave-mcp.exe' -Force
        Copy-Item -LiteralPath 'scripts/launch-mcp.cmd' -Destination 'dist/Open Noctave Lab MCP.cmd' -Force
        Copy-Item -LiteralPath 'scripts/launch-isolated.cmd' -Destination 'dist/Open Noctave Lab Isolated.cmd' -Force
        if (Test-Path -LiteralPath 'dist/Open DAW.cmd' -PathType Leaf) {
            Copy-Item -LiteralPath 'scripts/launch.cmd' -Destination 'dist/Open DAW.cmd' -Force
        }
    }
    Write-Output $destinationPath
} finally {
    if ($staging -and (Test-Path -LiteralPath $staging -PathType Container)) {
        $stageItem = Get-Item -LiteralPath $staging -Force
        if ($stageItem.FullName -eq $staging -and
            (Split-Path -Parent $stageItem.FullName) -eq $parent -and
            $stageItem.Name -match '^\.noctave-release-[a-f0-9]{32}$' -and
            -not ($stageItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            Remove-Item -LiteralPath $stageItem.FullName -Recurse -Force -ErrorAction Continue
        }
    }
    Pop-Location
}
