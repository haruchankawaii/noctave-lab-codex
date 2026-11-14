# Source this script before invoking Cargo on Windows. These variables apply to
# the current process only; it does not install drivers or change Windows audio.
$asioWorkspace = Split-Path -Parent $PSScriptRoot
if (-not $env:CPAL_ASIO_DIR) {
    $asioCachedSdk = Join-Path ([System.IO.Path]::GetTempPath()) 'asio_sdk'
    if (Test-Path -LiteralPath (Join-Path $asioCachedSdk 'common\asio.h')) {
        $env:CPAL_ASIO_DIR = $asioCachedSdk
    } else {
        $asioLocalSdk = Join-Path $asioWorkspace '.validation\deps\asio-sdk'
        if (-not (Test-Path -LiteralPath (Join-Path $asioLocalSdk 'common\asio.h'))) {
            $asioArchive = Join-Path $asioWorkspace '.validation\deps\asio-sdk.zip'
            $asioExtracted = Join-Path $asioWorkspace '.validation\deps\asio-sdk-download'
            New-Item -ItemType Directory -Path (Split-Path -Parent $asioArchive) -Force | Out-Null
            Invoke-WebRequest -Uri 'https://download.steinberg.net/sdk_downloads/ASIO-SDK_2.3.4_2025-10-15.zip' -OutFile $asioArchive
            Expand-Archive -LiteralPath $asioArchive -DestinationPath $asioExtracted -Force
            $asioHeader = Get-ChildItem -LiteralPath $asioExtracted -Recurse -Filter 'asio.h' | Select-Object -First 1
            if (-not $asioHeader) { throw 'ASIO SDK archive did not contain common/asio.h' }
            $asioLocalSdk = Split-Path -Parent $asioHeader.DirectoryName
        }
        $env:CPAL_ASIO_DIR = $asioLocalSdk
    }
}
if (-not $env:LIBCLANG_PATH) {
    $asioLocalClangRoot = Join-Path $asioWorkspace '.validation\deps\libclang'
    $asioLocalClang = if (Test-Path -LiteralPath $asioLocalClangRoot) {
        Get-ChildItem -LiteralPath $asioLocalClangRoot -Recurse -Filter 'libclang.dll' | Select-Object -First 1
    }
    $asioClangCandidates = @(
        $asioLocalClang.DirectoryName,
        'C:\Program Files\LLVM\bin',
        'C:\Program Files\RStudio\resources\app\bin\rsclang\x86_64'
    )
    foreach ($asioClangDirectory in $asioClangCandidates) {
        if ($asioClangDirectory -and (Test-Path -LiteralPath (Join-Path $asioClangDirectory 'libclang.dll'))) {
            $env:LIBCLANG_PATH = $asioClangDirectory
            break
        }
    }
    if (-not $env:LIBCLANG_PATH) {
        throw 'ASIO build requires libclang. Install LLVM or set LIBCLANG_PATH to the directory containing libclang.dll.'
    }
}
