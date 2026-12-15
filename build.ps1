param(
    [ValidateSet("Release", "Debug")]
    [string]$Config = "Release",
    [switch]$SkipTests,
    [switch]$Package
)

$ErrorActionPreference = "Stop"
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (-not (Test-Path $vswhere)) {
    throw "Visual Studio Installer / vswhere.exe not found at $vswhere"
}

$vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vsPath) {
    throw "MSVC x64 Build Tools not found via vswhere."
}

$vcvars = Join-Path $vsPath "VC\Auxiliary\Build\vcvars64.bat"
if (-not (Test-Path $vcvars)) {
    throw "vcvars64.bat not found at $vcvars"
}

$root = $PSScriptRoot
$buildDir = Join-Path $root "build"

$testStep = if ($SkipTests) { "" } else { " && ctest --test-dir `"$buildDir`" --output-on-failure" }
$cmd = "call `"$vcvars`" >nul && cmake -S `"$root`" -B `"$buildDir`" -G Ninja -DCMAKE_BUILD_TYPE=$Config && cmake --build `"$buildDir`"$testStep"
cmd /c $cmd
if ($LASTEXITCODE -ne 0) {
    throw "Build or tests failed with exit code $LASTEXITCODE"
}

if ($Package) {
    $exe = Join-Path $buildDir "GogoIsland.exe"
    $relTool = Join-Path $buildDir "release_tool.exe"
    $distDir = Join-Path $root "dist"
    & $relTool package-portable --exe $exe --repo-root $root --out-dir $distDir
    if ($LASTEXITCODE -ne 0) {
        throw "Packaging failed with exit code $LASTEXITCODE"
    }
}
