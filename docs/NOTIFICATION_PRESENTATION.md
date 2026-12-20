# Prayer notification presentation foundation

Milestone 1E-B2 separates three choices that must not affect one another:

- whether the prayer notch rests visibly on the desktop;
- whether a scheduled prayer reminder is enabled;
- how a due reminder is presented.

`src/notification.rs` owns the five typed styles and the versioned
`notification-presentation.txt` preference file. The default is Prayer Card.
Per-prayer overrides are represented independently for Fajr, Dhuhr, Asr,
Maghrib and Isha. Invalid or missing values recover to documented defaults.

The Direct2D host now renders all five choices as distinct presentations:

- **Indicator** keeps the refined triangular notch and illuminates its ring.
- **Time** expands to a thin capsule containing only the ring and scheduled time.
- **Prayer** uses the shared two-row prayer card.
- **Ambient** reuses the Prayer card and adds restrained peripheral illumination.
- **Immersive** uses the bell notch and one staggered elliptical-arc sweep.

Ambient and Immersive use an independent per-monitor layered window. The
overlay is topmost, click-through, non-activating and transparent outside the
effect; it never captures the desktop.

Milestone 1E-B3 adds clamped monotonic entrance timing, reduced-motion paths,
short silent previews, 3–30 second validated duration settings and idle frame
throttling. The tray menu exposes the global style, per-prayer overrides,
duration, intensity, animation, reduced-motion, sound, monitor target, all
five previews and reset-to-defaults without creating scheduler events.

## Coordinator and durability

The coordinator consumes the scheduler's stable event ID and absolute expiry
deadline. It rejects a second in-process presentation and discards expired
work. Compact styles defer while fullscreen is detected. Ambient and Immersive
may present over supported borderless fullscreen windows through their
click-through overlay. The durable scheduler remains the source of truth. A
reminder is acknowledged only after the layered window has completed its first
rendered frame; queued or fullscreen-deferred work is not acknowledged.

Preview presentations have no event ID, durable token or absolute deadline.
They do not touch prayer schedule state and are always silent. They inherit
the visual intensity, motion and monitor preferences, capped at eight seconds.

## Native overlay host

`src/overlay.rs` owns the temporary effect window. It:

1. creates one top-level `WS_POPUP` window with `WS_EX_LAYERED`,
   `WS_EX_TOPMOST`, `WS_EX_TOOLWINDOW`, `WS_EX_NOACTIVATE` and
   `WS_EX_TRANSPARENT`;
2. calls `SetWindowPos` with `SWP_NOACTIVATE` and never calls foreground or
   focus APIs while presenting;
3. derives geometry from the configured `HMONITOR`, converts pixels to DIPs
   with that monitor's effective DPI and recreates the backing bitmap at the
   monitor's pixel size;
4. hides and clears the overlay when the presentation is cancelled or expires.

Borderless fullscreen applications ordinarily allow a topmost overlay.
Exclusive fullscreen games, secure desktop and protected surfaces may not.
Waqt does not inject into games, hook render pipelines, bypass anti-cheat
systems or request elevation to force visibility.

## Accessibility limits

These layered custom-drawn presentations do not yet expose Microsoft UI
Automation providers or Narrator semantics. The notch remains mouse-oriented.
Reduced motion is implemented. Preview dismissal also has an Escape handler
when Waqt already owns keyboard focus; these no-activate transients do not take
focus merely to receive it. High Contrast-specific rendering and a non-overlay
equivalent still need work.
