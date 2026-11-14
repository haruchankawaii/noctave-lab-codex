param(
    [Parameter(Mandatory = $true)][string]$RuntimeDir,
    [ValidateSet('cpu', 'cuda')][string]$Device = 'cpu',
    [string]$Python = '',
    [string]$CancelFile = ''
)
$ErrorActionPreference = 'Stop'
# Only creates a venv under the explicitly selected runtime directory.
# The Python worker owns the JSON-lines progress protocol.
$separatorPython = $Python
if (-not $separatorPython) {
    $separatorLauncher = Get-Command py -ErrorAction SilentlyContinue
    if ($separatorLauncher) {
        foreach ($separatorVersion in @('-3.12', '-3.11')) {
            $separatorCandidate = & $separatorLauncher.Source $separatorVersion -c 'import sys; print(sys.executable)' 2>$null
            if ($LASTEXITCODE -eq 0 -and $separatorCandidate) {
                $separatorPython = $separatorCandidate.Trim()
                break
            }
        }
    }
    if (-not $separatorPython) {
        $separatorCommand = Get-Command python -ErrorAction SilentlyContinue
        if ($separatorCommand) { $separatorPython = $separatorCommand.Source }
    }
}
if (-not $separatorPython) {
    Write-Output '{"type":"error","message":"Install Python 3.11 or 3.12 first."}'
    exit 1
}
$separatorArguments = @((Join-Path $PSScriptRoot 'setup.py'), '--runtime-dir', $RuntimeDir, '--device', $Device)
if ($CancelFile) { $separatorArguments += @('--cancel-file', $CancelFile) }
& $separatorPython @separatorArguments
exit $LASTEXITCODE
