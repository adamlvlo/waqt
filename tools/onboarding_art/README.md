# Onboarding art

The soft scenery in the onboarding window (the waves, the mosque at night,
the globe's light and the minaret's plaza) is painted from the design
mockup and kept in `assets/onboarding` as PNG layers at 2x. The app decodes
each at the window's exact scale and draws what moves (the turning land,
the pin and the minaret's shadow) live on top.

- `gen.py` writes the mockup's screens as HTML (the design source).
- `layers.py` cuts the scenery out of them, one HTML file per layer.
- `lshot.js` renders each layer with Playwright at 2x on a clear background.
- `land.mjs` exports Natural Earth's 1:110m land (from `world-atlas`) as
  `land.bin`: a ring count, then per ring its point count and
  (longitude, latitude) pairs as i16 hundredths of a degree.

After rendering, each PNG is cropped to its painted area; the crop's place
in the 880 x 580 window is the layer's rectangle in `src/onboarding_window/art.rs`.
