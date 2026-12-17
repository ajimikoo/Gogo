$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $env:CARGO_TARGET_DIR = Join-Path $PSScriptRoot "target-r03"
    cargo build --release --locked
    if ($LASTEXITCODE) { throw 'Release build failed' }
    foreach ($name in 'slint','native','compositor') {
        $dir = New-Item -Force -ItemType Directory "../build/rust-$name"
        Set-Content -LiteralPath (Join-Path $dir renderer.txt) -Value $name -Encoding ascii
        $exe = Join-Path $dir GogoIsland.exe
        Copy-Item -LiteralPath target-r03/release/GogoIsland.exe -Destination $exe
        $log = Join-Path $dir renderer.log
        $probe = Start-Process -FilePath $exe -ArgumentList '--click-test' -WindowStyle Hidden -RedirectStandardError $log -PassThru -Wait
        if ($probe.ExitCode -or !(Select-String -Quiet -LiteralPath $log -Pattern "^renderer=$name$")) {
            throw "Cannot verify $name backend. See $log"
        }
    }
} finally { Pop-Location }
