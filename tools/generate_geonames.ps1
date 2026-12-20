param(
    [string]$SourceDir = "",
    [string]$Output = "src/prayer/data/cities.bin"
)

$ErrorActionPreference = "Stop"
$baseUrl = "https://download.geonames.org/export/dump"
$ownedTemp = $false
if ([string]::IsNullOrWhiteSpace($SourceDir)) {
    $SourceDir = Join-Path ([IO.Path]::GetTempPath()) "waqt-geonames"
    New-Item -ItemType Directory -Force -Path $SourceDir | Out-Null
    $ownedTemp = $true
}

$sources = @("cities15000.zip", "countryInfo.txt", "admin1CodesASCII.txt")
$expectedSha256 = @{
    "cities15000.zip" = "8A91BB932BB4561796CDD0B5B97506E821493ACAE970C7DB9D888A4E518D18B1"
    "countryInfo.txt" = "79F8F59EA01CBB40438BF1856DD6C2FF201F03F8FC72D0530B2646AAF603EF04"
    "admin1CodesASCII.txt" = "2E4867F5397ACB056EA26377601B57AF37CB4C81399770225018E9E439E91AD3"
}
foreach ($name in $sources) {
    $path = Join-Path $SourceDir $name
    if (-not (Test-Path -LiteralPath $path)) {
        Write-Host "Downloading $name"
        Invoke-WebRequest "$baseUrl/$name" -OutFile $path
    }
    $actual = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
    if ($actual -ne $expectedSha256[$name]) {
        throw "$name does not match the documented 2026-11-18 snapshot. Expected $($expectedSha256[$name]), got $actual. Review and update the snapshot metadata instead of silently generating different data."
    }
}

$countries = @{}
foreach ($line in [IO.File]::ReadLines((Join-Path $SourceDir "countryInfo.txt"))) {
    if ($line.StartsWith("#") -or [string]::IsNullOrWhiteSpace($line)) { continue }
    $fields = $line.Split("`t")
    if ($fields.Length -ge 5) { $countries[$fields[0]] = $fields[4] }
}

$regions = @{}
foreach ($line in [IO.File]::ReadLines((Join-Path $SourceDir "admin1CodesASCII.txt"))) {
    if ([string]::IsNullOrWhiteSpace($line)) { continue }
    $fields = $line.Split("`t")
    if ($fields.Length -ge 3) { $regions[$fields[0]] = $fields[1] }
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead((Join-Path $SourceDir "cities15000.zip"))
try {
    $entry = $zip.Entries | Where-Object { $_.Name -eq "cities15000.txt" } | Select-Object -First 1
    if ($null -eq $entry) { throw "cities15000.txt is missing from cities15000.zip" }
    $reader = [IO.StreamReader]::new($entry.Open(), [Text.Encoding]::UTF8)
    $cities = [Collections.Generic.List[object]]::new()
    try {
        while (($line = $reader.ReadLine()) -ne $null) {
            $f = $line.Split("`t")
            if ($f.Length -lt 18) { throw "Malformed GeoNames row: $line" }
            $country = if ($countries.ContainsKey($f[8])) { $countries[$f[8]] } else { $f[8] }
            $regionKey = "$($f[8]).$($f[10])"
            $region = if ($regions.ContainsKey($regionKey)) { $regions[$regionKey] } else { "" }
            $cities.Add([PSCustomObject]@{
                Id = [uint32]::Parse($f[0], [Globalization.CultureInfo]::InvariantCulture)
                Name = $f[1]
                Ascii = $f[2]
                Latitude = [double]::Parse($f[4], [Globalization.CultureInfo]::InvariantCulture)
                Longitude = [double]::Parse($f[5], [Globalization.CultureInfo]::InvariantCulture)
                CountryCode = $f[8]
                Country = $country
                Region = $region
                Population = [uint64]::Parse($(if ($f[14]) { $f[14] } else { "0" }), [Globalization.CultureInfo]::InvariantCulture)
                TimeZone = $f[17]
            })
        }
    } finally {
        $reader.Dispose()
    }
} finally {
    $zip.Dispose()
}

$cities = @($cities | Sort-Object Id)
$outputPath = [IO.Path]::GetFullPath((Join-Path (Get-Location) $Output))
New-Item -ItemType Directory -Force -Path ([IO.Path]::GetDirectoryName($outputPath)) | Out-Null
$stream = [IO.File]::Open($outputPath, [IO.FileMode]::Create, [IO.FileAccess]::Write, [IO.FileShare]::None)
$writer = [IO.BinaryWriter]::new($stream, [Text.Encoding]::UTF8, $false)
try {
    $writer.Write([Text.Encoding]::ASCII.GetBytes("WAQTCITY"))
    $writer.Write([uint16]1)
    $writer.Write([uint32]$cities.Count)
    foreach ($city in $cities) {
        $writer.Write([uint32]$city.Id)
        $writer.Write([double]$city.Latitude)
        $writer.Write([double]$city.Longitude)
        $writer.Write([uint64]$city.Population)
        foreach ($value in @($city.Name, $city.Ascii, $city.CountryCode, $city.Country, $city.Region, $city.TimeZone)) {
            $bytes = [Text.Encoding]::UTF8.GetBytes([string]$value)
            if ($bytes.Length -gt [uint16]::MaxValue) { throw "City field is too long for ID $($city.Id)" }
            $writer.Write([uint16]$bytes.Length)
            $writer.Write($bytes)
        }
    }
} finally {
    $writer.Dispose()
}

Write-Host "Generated $($cities.Count) cities at $outputPath"
Get-Item -LiteralPath $outputPath | Select-Object FullName, Length
Get-FileHash ($sources | ForEach-Object { Join-Path $SourceDir $_ }) -Algorithm SHA256 | Select-Object Path, Hash
if ($ownedTemp) { Write-Host "Downloaded sources retained at $SourceDir for checksum review." }
