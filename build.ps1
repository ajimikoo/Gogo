<#
.SYNOPSIS
    Unified Rust Native build and packaging script for Gogo.

.DESCRIPTION
    Builds Gogo from the repository root using Cargo (Windows.UI.Composition
    native backend), optionally runs the test suite, places the executable at
    build/GogoIsland.exe, and optionally creates a portable build/GogoIsland.zip.

.EXAMPLE
    .\build.ps1
    .\build.ps1 -Config Release -Package
    .\build.ps1 -Config Debug -SkipTests
#>
[CmdletBinding()]
param(
    [ValidateSet("Debug", "Release")]
    [string]$Config = "Release",

    [switch]$SkipTests,

    [switch]$Package,

    [switch]$Offline
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$RepoRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
Push-Location $RepoRoot

try {
    $cargoArgs = @("--locked")
    if ($Offline) {
        $cargoArgs += "--offline"
    }

    if (-not $SkipTests) {
        Write-Host "==> Running Rust test suite..." -ForegroundColor Cyan
        & cargo test @cargoArgs
        if ($LASTEXITCODE -ne 0) {
            throw "cargo test failed with exit code $LASTEXITCODE"
        }
    }

    $buildArgs = @("build") + $cargoArgs + @("--bin", "GogoIsland")
    $targetSubdir = "debug"
    if ($Config -eq "Release") {
        $buildArgs += "--release"
        $targetSubdir = "release"
    }

    Write-Host "==> Building Gogo ($Config)..." -ForegroundColor Cyan
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    & cargo @buildArgs
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }
    $sw.Stop()

    $sourceExe = Join-Path $RepoRoot "target\$targetSubdir\GogoIsland.exe"
    if (-not (Test-Path $sourceExe)) {
        throw "Expected executable not found at $sourceExe"
    }

    $buildDir = Join-Path $RepoRoot "build"
    New-Item -ItemType Directory -Force -Path $buildDir | Out-Null

    $destExe = Join-Path $buildDir "GogoIsland.exe"
    Copy-Item -Path $sourceExe -Destination $destExe -Force

    $exeInfo = Get-Item $destExe
    $exeHash = (Get-FileHash -Path $destExe -Algorithm SHA256).Hash
    Write-Host ("==> Built: {0} ({1:N0} bytes, {2:N2} MiB) in {3:N2}s" -f $destExe, $exeInfo.Length, ($exeInfo.Length / 1MB), $sw.Elapsed.TotalSeconds) -ForegroundColor Green
    Write-Host "    SHA-256: $exeHash"

    if ($Package) {
        $zipPath = Join-Path $buildDir "GogoIsland.zip"
        if (Test-Path $zipPath) {
            Remove-Item -Path $zipPath -Force
        }

        $stagingDir = Join-Path ([System.IO.Path]::GetTempPath()) ("gogoisland-stage-" + [System.Guid]::NewGuid().ToString("N"))
        New-Item -ItemType Directory -Force -Path $stagingDir | Out-Null
        try {
            Copy-Item -Path $destExe -Destination (Join-Path $stagingDir "GogoIsland.exe") -Force
            foreach ($doc in @("README.md", "LICENSE")) {
                $docPath = Join-Path $RepoRoot $doc
                if (Test-Path $docPath) {
                    Copy-Item -Path $docPath -Destination (Join-Path $stagingDir $doc) -Force
                }
            }
            $brandDir = New-Item -ItemType Directory -Path (Join-Path $stagingDir "assets")
            Copy-Item -Path (Join-Path $RepoRoot "assets\gogo-horizontal-*.svg") -Destination $brandDir.FullName
            Compress-Archive -Path (Join-Path $stagingDir "*") -DestinationPath $zipPath -CompressionLevel Optimal -Force
        }
        finally {
            if (Test-Path $stagingDir) {
                Remove-Item -Path $stagingDir -Recurse -Force
            }
        }

        $zipInfo = Get-Item $zipPath
        $zipHash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash
        Write-Host ("==> Packaged: {0} ({1:N0} bytes, {2:N2} MiB)" -f $zipPath, $zipInfo.Length, ($zipInfo.Length / 1MB)) -ForegroundColor Green
        Write-Host "    SHA-256: $zipHash"
    }
}
finally {
    Pop-Location
}
