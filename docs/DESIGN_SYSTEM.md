# Waqt design foundations

Waqt should feel calm, reverent, exact and unobtrusive. The next prayer is the primary visual moment. Lime is reserved for time, focus and meaningful emphasis; ordinary chrome stays in the neutral ramp.

The source-of-truth implementation tokens live in `src/design.rs`. They cover the exact brand palette, semantic dark surfaces and text, typography sizes, a 4-DIP spacing grid, radii, control and hit-target sizes, borders, focus treatment and interaction states.

## Accessibility foundation

The immediate-mode control layer provides shared visual states and a visible focus-ring primitive. Text fields currently use the focused state. This is only a visual foundation: the current layered notch does not expose a complete keyboard focus tree or Microsoft UI Automation providers, so Waqt does not yet claim Narrator support.

A standalone settings/dashboard window will need:

- deterministic Tab and Shift+Tab order, arrow-key movement within radio groups and Space/Enter activation;
- accessible name, role, value, state and bounding rectangle for every custom control;
- `WM_GETOBJECT` handling and UI Automation providers, or native child controls where appropriate;
- High Contrast, text scaling, reduced-motion and theme-change testing;
- focus restoration when dialogs or the tray return control to the window.

Visible navigation is Prayer Times first, then Media and Water, with
Performance available but off by default. The standalone settings window
groups its pages as Overview, Prayer times, Reminders and Adhan & audio;
Appearance, Notch & layout and Modules; then General and Privacy. It still
needs a complete keyboard focus model and UI Automation.

## Future native glass strategy

The current notch is a per-pixel-alpha `WS_EX_LAYERED` popup presented with `UpdateLayeredWindow`. It should remain opaque or nearly opaque; desktop capture, undocumented blur APIs and nested translucent cards are out of scope.

The future activatable standalone window can use documented DWM backdrop attributes on supported Windows versions:

1. Use a conventional top-level window and Direct2D content surface.
2. Request Mica for the window-level backdrop, or transient Acrylic only for a small flyout where readability remains stable.
3. Keep forms, prayer rows and text fields on opaque semantic surfaces.
4. Detect unsupported, High Contrast, remote-session and transparency-disabled cases and fall back to `SURFACE`/`SURFACE_RAISED`.
5. Preserve native caption behaviour unless a custom title bar can match keyboard, DPI and accessibility behaviour.

The visual-token structure is adapted from Unslop by Damir Sokolovsky, CC BY 4.0.
