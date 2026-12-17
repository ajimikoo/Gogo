param([string[]]$Scenarios = @('idle','compact','expanded','lyrics','stopwatch','grid'))
$ErrorActionPreference = 'Stop'
$root = Join-Path $PSScriptRoot '../build/audit-r03/performance'
New-Item -ItemType Directory -Force $root | Out-Null
foreach ($scene in $Scenarios) {
    foreach ($name in 'slint','native') {
        $exe = Join-Path $PSScriptRoot "../build/rust-$name/GogoIsland.exe"
        $prefix = Join-Path $root "$name-$scene"
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $p = Start-Process -FilePath $exe -ArgumentList "--observe $scene" -WindowStyle Hidden -RedirectStandardError "$prefix.err" -RedirectStandardOutput "$prefix.txt" -PassThru
        $rows = while (!$p.WaitForExit(1000)) {
            $p.Refresh()
            [pscustomobject]@{ ms=$clock.ElapsedMilliseconds; cpu_ms=$p.TotalProcessorTime.TotalMilliseconds; threads=$p.Threads.Count; working=$p.WorkingSet64; commit=$p.PrivateMemorySize64; logical_processors=[Environment]::ProcessorCount }
        }
        $p.WaitForExit()
        if ($p.ExitCode -or !(Select-String -Quiet -LiteralPath "$prefix.err" -Pattern "^renderer=$name$")) { throw "$name $scene failed" }
        $rows | Export-Csv -NoTypeInformation "$prefix.csv"
        Get-Content "$prefix.txt"
    }
}
