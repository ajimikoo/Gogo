<#
.SYNOPSIS
    Release packaging and version synchronization helper for Gogo (Rust Native).

.DESCRIPTION
    Replaces the legacy C++ tools/release_tool.cpp utility. Supports:
      - version          : prints and verifies VERSION matches Cargo.toml
      - prepare-version  : synchronizes VERSION, Cargo.toml, Cargo.lock, and CHANGELOG.md
      - package-portable : packages dist/GogoIsland-v<ver>-win-x64.zip and SHA256SUMS.txt
      - validate-release : verifies zip contents and SHA-256 checksums

.EXAMPLE
    .\tools\release.ps1 -Action version
    .\tools\release.ps1 -Action prepare-version -Version 0.2.1 -DryRun
    .\tools\release.ps1 -Action package-portable -ExePath .\build\GogoIsland.exe -OutDir .\dist
    .\tools\release.ps1 -Action validate-release -DistDir .\dist
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("version", "prepare-version", "package-portable", "validate-release")]
    [string]$Action,

    [string]$Version,

    [string]$ExePath,

    [string]$OutDir,

    [string]$DistDir,

    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$RepoRoot = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)

function Get-RepoVersion {
    $verFile = Join-Path $RepoRoot "VERSION"
    if (-not (Test-Path $verFile)) {
        throw "VERSION file not found at $verFile"
    }
    $ver = (Get-Content $verFile -Raw).Trim()
    if ($ver -notmatch '^\d+\.\d+\.\d+$') {
        throw "Invalid semver in VERSION: '$ver'"
    }
    return $ver
}

function Get-CargoVersion {
    $cargoFile = Join-Path $RepoRoot "Cargo.toml"
    $content = Get-Content $cargoFile -Raw
    if ($content -match '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"') {
        return $Matches[1]
    }
    throw "Could not parse package version from Cargo.toml"
}

switch ($Action) {
    "version" {
        $ver = Get-RepoVersion
        $cargoVer = Get-CargoVersion
        if ($ver -ne $cargoVer) {
            throw "Version mismatch: VERSION='$ver' vs Cargo.toml='$cargoVer'"
        }
        Write-Output $ver
    }

    "prepare-version" {
        if (-not $Version -or $Version -notmatch '^\d+\.\d+\.\d+$') {
            throw "Parameter -Version must be a valid X.Y.Z semver string"
        }
        $currentVer = Get-RepoVersion
        $cargoVer = Get-CargoVersion
        $today = (Get-Date).ToUniversalTime().ToString("yyyy-MM-dd")

        if ($DryRun) {
            Write-Host "[DRY-RUN] Current VERSION=$currentVer, Cargo.toml=$cargoVer -> target=$Version (date=$today)"
            Write-Host "[DRY-RUN] Would update VERSION, Cargo.toml, Cargo.lock, and CHANGELOG.md"
            return
        }

        Set-Content -Path (Join-Path $RepoRoot "VERSION") -Value ($Version + "`n") -NoNewline -Encoding UTF8

        $cargoPath = Join-Path $RepoRoot "Cargo.toml"
        $cargoRaw = Get-Content $cargoPath -Raw
        $updatedCargo = [regex]::Replace($cargoRaw, '(?m)^version\s*=\s*"\d+\.\d+\.\d+"', "version = `"$Version`"", 1)
        Set-Content -Path $cargoPath -Value $updatedCargo -NoNewline -Encoding UTF8

        Push-Location $RepoRoot
        try {
            & cargo update --workspace
            if ($LASTEXITCODE -ne 0) {
                throw "cargo update --workspace failed with exit code $LASTEXITCODE"
            }
        }
        finally {
            Pop-Location
        }

        $changelogPath = Join-Path $RepoRoot "CHANGELOG.md"
        if (Test-Path $changelogPath) {
            $cl = Get-Content $changelogPath -Raw
            if ($cl -notmatch ("(?m)^## \[" + [regex]::Escape($Version) + "\]")) {
                $cl = $cl -replace '(?m)^## \[Unreleased\]\s*\r?\n', "## [Unreleased]`r`n`r`n## [$Version] - $today`r`n"
                Set-Content -Path $changelogPath -Value $cl -NoNewline -Encoding UTF8
            }
        }

        Write-Host "Prepared version $Version across VERSION, Cargo.toml, Cargo.lock, and CHANGELOG.md" -ForegroundColor Green
    }

    "package-portable" {
        $ver = if ($Version) { $Version } else { Get-RepoVersion }
        $cargoVer = Get-CargoVersion
        if ($ver -ne $cargoVer) {
            throw "Version mismatch: requested/VERSION='$ver' vs Cargo.toml='$cargoVer'"
        }
        if (-not $ExePath) {
            $ExePath = Join-Path $RepoRoot "build\GogoIsland.exe"
        }
        if (-not (Test-Path $ExePath)) {
            throw "Executable not found at $ExePath"
        }
        if (-not $OutDir) {
            $OutDir = Join-Path $RepoRoot "dist"
        }
        New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

        $archiveName = "GogoIsland-v$ver-win-x64.zip"
        $zipPath = Join-Path $OutDir $archiveName
        if (Test-Path $zipPath) {
            Remove-Item $zipPath -Force
        }

        $stage = Join-Path ([System.IO.Path]::GetTempPath()) ("gogoisland-release-" + [System.Guid]::NewGuid().ToString("N"))
        New-Item -ItemType Directory -Force -Path $stage | Out-Null
        try {
            Copy-Item -Path $ExePath -Destination (Join-Path $stage "GogoIsland.exe") -Force
            foreach ($f in @("README.md", "LICENSE", "CHANGELOG.md")) {
                $p = Join-Path $RepoRoot $f
                if (Test-Path $p) {
                    Copy-Item -Path $p -Destination (Join-Path $stage $f) -Force
                }
            }
            $brandDir = New-Item -ItemType Directory -Path (Join-Path $stage "assets")
            Copy-Item -Path (Join-Path $RepoRoot "assets\gogo-horizontal-*.svg") -Destination $brandDir.FullName
            Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zipPath -CompressionLevel Optimal -Force
        }
        finally {
            if (Test-Path $stage) {
                Remove-Item $stage -Recurse -Force
            }
        }

        $zipHash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
        $sumsPath = Join-Path $OutDir "SHA256SUMS.txt"
        @(
            "$zipHash  $archiveName"
        ) | Set-Content -Path $sumsPath -Encoding ASCII

        Write-Host "Packaged $zipPath ($zipHash)" -ForegroundColor Green
    }

    "validate-release" {
        $ver = if ($Version) { $Version } else { Get-RepoVersion }
        if (-not $DistDir) {
            $DistDir = Join-Path $RepoRoot "dist"
        }
        $archiveName = "GogoIsland-v$ver-win-x64.zip"
        $zipPath = Join-Path $DistDir $archiveName
        $sumsPath = Join-Path $DistDir "SHA256SUMS.txt"

        if (-not (Test-Path $zipPath)) { throw "Missing archive: $zipPath" }
        if (-not (Test-Path $sumsPath)) { throw "Missing checksums: $sumsPath" }

        $actualHash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
        $sums = Get-Content $sumsPath
        $expectedLine = "$actualHash  $archiveName"
        if ($sums -notcontains $expectedLine) {
            throw "Checksum mismatch for $archiveName in $sumsPath"
        }

        $extractDir = Join-Path ([System.IO.Path]::GetTempPath()) ("gogoisland-validate-" + [System.Guid]::NewGuid().ToString("N"))
        try {
            Expand-Archive -Path $zipPath -DestinationPath $extractDir -Force
            if (-not (Test-Path (Join-Path $extractDir "GogoIsland.exe"))) {
                throw "Archive $archiveName does not contain GogoIsland.exe"
            }
            if (-not (Test-Path (Join-Path $extractDir "LICENSE"))) {
                throw "Archive $archiveName does not contain LICENSE"
            }
        }
        finally {
            if (Test-Path $extractDir) {
                Remove-Item $extractDir -Recurse -Force
            }
        }

        Write-Host "Validated release artifact $archiveName (SHA-256: $actualHash)" -ForegroundColor Green
    }
}
