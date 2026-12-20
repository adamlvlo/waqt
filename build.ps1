# Builds a Waqt release: waqt.exe (build.rs gives it its icon and version
# details), a self-test run against a scratch data folder, and the Inno
# Setup installer.
#
#   .\build.ps1                       -> dist\WaqtSetup-<version>.exe
#   .\build.ps1 -OutDir $HOME\Desktop
#   .\build.ps1 -SkipInstaller        (exe only)
#   .\build.ps1 -InstallerOnly        (installer from an exe built earlier)
[CmdletBinding()]
param(
    # Defaults to dist\ next to this script.
    [string]$OutDir = '',
    [switch]$InstallerOnly,
    [switch]$SkipInstaller,
    [switch]$NoSelfTest
)
Set-StrictMode -Version 3
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    if (-not $OutDir) { $OutDir = Join-Path $PSScriptRoot 'dist' }
    $manifest = Get-Content (Join-Path $PSScriptRoot 'Cargo.toml') -Raw
    if ($manifest -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw 'No version in Cargo.toml' }
    $version = $Matches[1]
    $exe = Join-Path $PSScriptRoot 'target\release\waqt.exe'
    Write-Host "Building Waqt $version"

    if (-not $InstallerOnly) {
        cargo build --release
        if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

        # build.rs links the resources in; make sure Windows can read them.
        $info = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($exe)
        if ($info.ProductName -ne 'Waqt' -or $info.ProductVersion -ne $version) {
            throw "waqt.exe has no readable version details (found '$($info.ProductName) $($info.ProductVersion)')"
        }
        Write-Host "waqt.exe: $($info.ProductName) $($info.ProductVersion), $([math]::Round((Get-Item $exe).Length / 1MB, 2)) MB"
    }

    if (-not ($NoSelfTest -or $InstallerOnly)) {
        $scratch = Join-Path ([System.IO.Path]::GetTempPath()) 'waqt-selftest'
        if (Test-Path $scratch) { Remove-Item $scratch -Recurse -Force }
        $null = New-Item -ItemType Directory -Path $scratch
        $report = Join-Path $scratch 'report.txt'
        $env:WAQT_DATA_DIR = $scratch
        $env:WAQT_SELFTEST_OUT = $report
        try {
            Start-Process -FilePath $exe -ArgumentList '--selftest' -Wait
        } finally {
            Remove-Item Env:WAQT_DATA_DIR, Env:WAQT_SELFTEST_OUT -ErrorAction SilentlyContinue
        }
        $lines = Get-Content $report
        $failed = $lines -like 'FAIL*'
        $passed = $lines -like 'OK*'
        Write-Host "Self-test: $(@($passed).Count) passed, $(@($failed).Count) failed"
        if ($failed) {
            $failed | ForEach-Object { Write-Host $_ }
            throw 'Self-test failed'
        }
    }

    if ($SkipInstaller) { return }

    # Inno Setup 6: $env:ISCC wins, then the per-user and machine-wide installs.
    $candidates = @($env:ISCC) + @(
        "$env:LOCALAPPDATA\Programs\InnoSetup6",
        "${env:ProgramFiles(x86)}\Inno Setup 6",
        "$env:ProgramFiles\Inno Setup 6"
    ).ForEach({ Join-Path $_ 'ISCC.exe' })
    $compiler = $candidates.Where({ $_ -and (Test-Path $_) }, 'First')
    if (-not $compiler) { throw 'Inno Setup 6 was not found. Install it, or point $env:ISCC at ISCC.exe.' }

    $null = New-Item -ItemType Directory -Path $OutDir -Force
    & $compiler[0] "/DAppVersion=$version" "/DOutDir=$OutDir" (Join-Path $PSScriptRoot 'installer\waqt.iss')
    if ($LASTEXITCODE -ne 0) { throw 'The installer did not build' }
    Write-Host "Installer: $(Join-Path $OutDir "WaqtSetup-$version.exe")"
} finally {
    Pop-Location
}
