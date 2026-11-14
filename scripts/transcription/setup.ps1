param(
    [Parameter(Mandatory = $true)][string]$RuntimeDir,
    [ValidateSet('cpu', 'cuda')][string]$Device = 'cpu',
    [string]$Python = '',
    [string]$CancelFile = ''
)
$ErrorActionPreference = 'Stop'
$transcriptionPython = $Python
if (-not $transcriptionPython) {
    $transcriptionLauncher = Get-Command py -ErrorAction SilentlyContinue
    if ($transcriptionLauncher) {
        foreach ($transcriptionVersion in @('-3.12', '-3.11')) {
            $transcriptionCandidate = & $transcriptionLauncher.Source $transcriptionVersion -c 'import sys; print(sys.executable)' 2>$null
            if ($LASTEXITCODE -eq 0 -and $transcriptionCandidate) {
                $transcriptionPython = $transcriptionCandidate.Trim()
                break
            }
        }
    }
    if (-not $transcriptionPython) {
        $transcriptionCommand = Get-Command python -ErrorAction SilentlyContinue
        if ($transcriptionCommand) { $transcriptionPython = $transcriptionCommand.Source }
    }
}
if (-not $transcriptionPython) {
    Write-Output '{"type":"error","message":"Install Python 3.11 or 3.12 first."}'
    exit 1
}
$transcriptionArguments = @((Join-Path $PSScriptRoot 'setup.py'), '--runtime-dir', $RuntimeDir, '--device', $Device)
if ($CancelFile) { $transcriptionArguments += @('--cancel-file', $CancelFile) }
& $transcriptionPython @transcriptionArguments
exit $LASTEXITCODE
