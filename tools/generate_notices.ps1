# Regenerates THIRD_PARTY_NOTICES.txt: the bundled assets (tools/about.hbs),
# the SIL Open Font License from assets/fonts/OFL.txt, and every Rust crate
# in the Windows build with its licence, gathered by cargo-about.
#
#   cargo install cargo-about --locked --features cli
#   powershell -ExecutionPolicy Bypass -File tools/generate_notices.ps1
#
# Run it after adding or updating a dependency; the build fails a unit test
# if a bundled asset goes missing from the file.

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    $raw = Join-Path ([IO.Path]::GetTempPath()) "waqt-notices.txt"
    cargo about generate -c tools/about.toml tools/about.hbs -o $raw
    if ($LASTEXITCODE -ne 0) { throw "cargo about failed" }
    # The licence itself, from the first line of the OFL banner on.
    $ofl = [IO.File]::ReadAllText((Join-Path $root "assets/fonts/OFL.txt"))
    $start = $ofl.IndexOf("-----------------------------------------------------------`nSIL OPEN FONT LICENSE")
    if ($start -lt 0) { $start = $ofl.IndexOf("SIL OPEN FONT LICENSE") }
    $text = [IO.File]::ReadAllText($raw).Replace("@@OFL@@", $ofl.Substring($start).Trim())
    $text = $text.Replace("`r`n", "`n")
    [IO.File]::WriteAllText((Join-Path $root "THIRD_PARTY_NOTICES.txt"), $text, (New-Object Text.UTF8Encoding $false))
    Write-Host "Wrote THIRD_PARTY_NOTICES.txt"
} finally {
    Pop-Location
}
