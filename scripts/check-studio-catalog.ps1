param(
    [Parameter(Mandatory)]
    [string]$ReleaseDirectory
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $ReleaseDirectory).Path
$application = Join-Path $root 'Noctave Lab.exe'
$catalog = Join-Path $PSScriptRoot '../assets/programs.json'
$banks = Get-Content -LiteralPath $catalog -Raw -Encoding UTF8 | ConvertFrom-Json
if (!$banks.Count) { throw 'Empty Studio catalog' }
$total = 0
foreach ($bank in $banks) {
    $plugin = (Resolve-Path -LiteralPath (Join-Path $root "Plugins/$($bank.source).vst3")).Path
    $stdout = [IO.Path]::GetTempFileName()
    $stderr = [IO.Path]::GetTempFileName()
    try {
        $process = Start-Process -FilePath $application -WindowStyle Hidden -PassThru `
            -ArgumentList ('--noctave-programs "' + $plugin + '"') `
            -RedirectStandardOutput $stdout -RedirectStandardError $stderr
        if (!$process.WaitForExit(45000)) {
            $process.Kill()
            $process.WaitForExit()
            throw "Timeout reading $($bank.source)"
        }
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) {
            throw "Cannot read $($bank.source). $(Get-Content -LiteralPath $stderr -Raw)"
        }
        $actual = Get-Content -LiteralPath $stdout -Raw -Encoding UTF8 | ConvertFrom-Json
        $parameters = @($actual.choices | ForEach-Object { $_[0] })
        if ($actual.class -cne $bank.class -or $actual.source -cne $bank.source -or
            $bank.param -notin $parameters -or $actual.names.Count -ne $bank.names.Count) {
            throw "Catalog mismatch for $($bank.source)"
        }
        for ($i = 0; $i -lt $bank.names.Count; $i++) {
            if ($actual.names[$i] -cne $bank.names[$i]) {
                throw "$($bank.source) program $i expected '$($bank.names[$i])', found '$($actual.names[$i])'"
            }
        }
        Write-Output "$($bank.source) $($actual.names.Count) OK"
        $total += $actual.names.Count
    } finally {
        Remove-Item -LiteralPath $stdout, $stderr -ErrorAction SilentlyContinue
    }
}
Write-Output "$total programs verified"
