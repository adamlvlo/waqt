param([string]$BrowserPath = "")

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$projectRoot = Split-Path -Parent $PSScriptRoot
$source = Join-Path $projectRoot "assets\branding\Waqt Icon.svg"
$output = Join-Path $projectRoot "assets\branding\generated"
$scratch = Join-Path $projectRoot "target\brand-render"
$sizes = @(16, 20, 24, 32, 48, 256)

if (-not (Test-Path -LiteralPath $source)) { throw "Missing source artwork: $source" }

if (-not $BrowserPath) {
    $candidates = @(
        "$env:ProgramFiles\Google\Chrome\Application\chrome.exe",
        "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe",
        "$env:LOCALAPPDATA\Microsoft\Edge\Application\msedge.exe"
    )
    $BrowserPath = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if (-not $BrowserPath -or -not (Test-Path -LiteralPath $BrowserPath)) { throw "Chrome or Edge is required to rasterize the source SVG" }

New-Item -ItemType Directory -Force -Path $output, $scratch | Out-Null
$sourceUri = ([Uri](Resolve-Path -LiteralPath $source).Path).AbsoluteUri
$htmlPath = Join-Path $scratch "waqt-master.html"
$masterPath = Join-Path $scratch "waqt-master-1024.png"
$profile = Join-Path $scratch "browser-profile-master"
$html = @"
<!doctype html><html><head><meta charset="utf-8"><style>
html,body{width:100%;height:100%;margin:0;overflow:hidden;background:transparent}
img{display:block;width:100%;height:100%;object-fit:contain}
</style></head><body><img src="$sourceUri" alt=""></body></html>
"@
[IO.File]::WriteAllText($htmlPath, $html, [Text.UTF8Encoding]::new($false))
$arguments = @(
    "--headless=new", "--disable-gpu", "--hide-scrollbars", "--virtual-time-budget=1000",
    "--default-background-color=00000000", "--user-data-dir=$profile",
    "--screenshot=$masterPath", "--window-size=1024,1024", ([Uri]$htmlPath).AbsoluteUri
)
$stdout = Join-Path $scratch "browser-master.out"
$stderr = Join-Path $scratch "browser-master.err"
$process = Start-Process -FilePath $BrowserPath -ArgumentList $arguments -Wait -PassThru -WindowStyle Hidden `
    -RedirectStandardOutput $stdout -RedirectStandardError $stderr
if ($process.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $masterPath)) {
    throw "Browser rasterization failed (exit $($process.ExitCode))"
}

Add-Type -AssemblyName System.Drawing
$master = [Drawing.Bitmap]::FromFile($masterPath)
foreach ($size in $sizes) {
    $pngPath = Join-Path $output "waqt-$size.png"
    $bitmap = [Drawing.Bitmap]::new($size, $size, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $graphics.Clear([Drawing.Color]::Transparent)
    $graphics.CompositingMode = [Drawing.Drawing2D.CompositingMode]::SourceCopy
    $graphics.CompositingQuality = [Drawing.Drawing2D.CompositingQuality]::HighQuality
    $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $graphics.DrawImage($master, 0, 0, $size, $size)
    $graphics.Dispose()
    $bitmap.Save($pngPath, [Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
}
$master.Dispose()

# Windows Vista and later accept PNG-compressed images inside ICO containers.
$icoPath = Join-Path $projectRoot "assets\branding\Waqt.ico"
$images = foreach ($size in $sizes) {
    $path = Join-Path $output "waqt-$size.png"
    [pscustomobject]@{ Size = $size; Bytes = [IO.File]::ReadAllBytes($path) }
}
$stream = [IO.MemoryStream]::new()
$writer = [IO.BinaryWriter]::new($stream)
$writer.Write([uint16]0); $writer.Write([uint16]1); $writer.Write([uint16]$images.Count)
$offset = 6 + 16 * $images.Count
foreach ($image in $images) {
    $dimension = if ($image.Size -eq 256) { 0 } else { $image.Size }
    $writer.Write([byte]$dimension); $writer.Write([byte]$dimension)
    $writer.Write([byte]0); $writer.Write([byte]0)
    $writer.Write([uint16]1); $writer.Write([uint16]32)
    $writer.Write([uint32]$image.Bytes.Length); $writer.Write([uint32]$offset)
    $offset += $image.Bytes.Length
}
foreach ($image in $images) { $writer.Write($image.Bytes) }
$writer.Flush()
[IO.File]::WriteAllBytes($icoPath, $stream.ToArray())
$writer.Dispose(); $stream.Dispose()

Write-Host "Generated $($sizes.Count) PNGs and $icoPath from the unchanged source SVG"
