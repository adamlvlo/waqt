# Convert the .raw frames written by --render-settings and --render-motion
# (u32 width, u32 height, then BGRA rows) into PNG files beside them.
#   .\tools\raw2png.ps1 motion-render
param([Parameter(Mandatory)][string]$Dir)
Add-Type -AssemblyName System.Drawing
Get-ChildItem $Dir -Filter *.raw | ForEach-Object {
    $bytes = [IO.File]::ReadAllBytes($_.FullName)
    $w = [BitConverter]::ToInt32($bytes, 0)
    $h = [BitConverter]::ToInt32($bytes, 4)
    $bmp = New-Object Drawing.Bitmap $w, $h, ([Drawing.Imaging.PixelFormat]::Format32bppPArgb)
    $data = $bmp.LockBits((New-Object Drawing.Rectangle 0, 0, $w, $h), 'WriteOnly', $bmp.PixelFormat)
    for ($y = 0; $y -lt $h; $y++) {
        [Runtime.InteropServices.Marshal]::Copy($bytes, 8 + $y * $w * 4, [IntPtr]($data.Scan0.ToInt64() + $y * $data.Stride), $w * 4)
    }
    $bmp.UnlockBits($data)
    $out = [IO.Path]::ChangeExtension($_.FullName, 'png')
    $bmp.Save($out, [Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    Write-Host $out
}
