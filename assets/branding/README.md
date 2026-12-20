# Waqt branding

`Waqt Icon.svg` and `Waqt written.svg` are the current project-owner-supplied artwork and remain the source of truth. The build tooling must not rewrite them.

- `Waqt Icon.svg` is the square application and tray mark used to produce the Windows raster assets.
- `Waqt written.svg` is the written Waqt wordmark for branded presentation surfaces.

The former `Waqt.svg` artwork has been retired and must not be recreated or used as a fallback.

`Waqt.ico` and the PNG files in `generated/` are mechanical raster exports of `Waqt Icon.svg`. Rebuild them with:

```powershell
powershell -ExecutionPolicy Bypass -File tools/build_brand_assets.ps1
```

The artwork's ownership, attribution and licensing remain those supplied by the project owner. These generated exports add no separate licence.
