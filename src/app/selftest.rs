//! `waqt --selftest`: draw every state of a hidden notch and the settings
//! window offscreen and report what came out, one line per check.
//! `waqt --render-settings <dir>`: write the settings pages as raw frames.
//! `waqt --render-onboarding <dir>`: the same for the onboarding steps.
//! `waqt --render-motion <dir>`: play the notch's motions on a fixed clock
//! and write contact sheets of their frames, plus per-frame numbers.

use std::fmt::Write as _;
use std::path::Path;

use super::layout::Mode;
use super::{with_app, App, ID_ACK, ID_SHAPE, OWNER_APP, OWNER_TOAST};
use crate::notification::NotificationStyle;
use crate::settings_window::{Page, SettingsWindow};
use crate::store::{Edge, NotchStyle, PillModule};

/// Collects check results.
#[derive(Default)]
struct Report {
    text: String,
    failed: usize,
}

impl Report {
    fn check(&mut self, ok: bool, name: &str, detail: impl std::fmt::Display) {
        if !ok {
            self.failed += 1;
        }
        let _ = writeln!(self.text, "{:<4} {name:<40} {detail}", if ok { "OK" } else { "FAIL" });
    }

    fn info(&mut self, line: impl std::fmt::Display) {
        let _ = writeln!(self.text, "INFO {line}");
    }
}

/// Draw the notch settled at its target and describe the frame.
fn settle(app: &mut App) -> (bool, usize, usize, (f32, f32)) {
    let target = app.target();
    app.size = target;
    app.velocity = (0.0, 0.0, 0.0);
    // Draw as if the shape changed long ago, so content has faded in.
    app.mode_at = -10.0;
    app.render(target, 0.0);
    (app.gfx.last_err.is_none(), app.gfx.coverage(), app.gfx.bright(), (target.0, target.1))
}

fn close(app: &mut App) {
    app.open = false;
    app.showing = None;
    app.queue.clear();
    app.keyboard = None;
}

fn resting_styles(app: &mut App, report: &mut Report) {
    for style in NotchStyle::ALL {
        for edge in [Edge::Top, Edge::Bottom] {
            close(app);
            app.settings.style = style;
            app.settings.edge = edge;
            app.place();
            let (ok, covered, _, size) = settle(app);
            let drawn = style == NotchStyle::Hidden || covered > 100;
            report.check(ok && drawn, &format!("resting {} on the {}", style.key(), edge.key()), format!("{:.0}x{:.0}, {covered} px", size.0, size.1));
            // The resting notch answers clicks on its own shape only.
            let shape = app.hits.iter().find(|h| h.module == OWNER_APP && h.id == ID_SHAPE).map(|h| h.rect);
            if let (Some(r), true) = (shape, style != NotchStyle::Hidden) {
                let centre = app.hit_at(r.cx(), r.cy()).is_some_and(|h| h.id == ID_SHAPE);
                report.check(centre, &format!("resting {} takes clicks", style.key()), format!("at {:.0},{:.0}", r.cx(), r.cy()));
            }
        }
    }
    // The floating Pill sits off the edge; the triangle touches it.
    close(app);
    app.settings.edge = Edge::Top;
    app.settings.style = NotchStyle::Pill;
    app.place();
    settle(app);
    report.check(app.float_gap > 0.0, "pill floats off the edge", format!("gap {:.1}", app.float_gap));
    // Beside the time: Off shows nothing, Water always has its ring, and
    // a module that is switched off shows nothing either.
    let (chosen, hidden) = (app.settings.pill_module, app.settings.hidden_panels.clone());
    app.settings.pill_module = PillModule::Off;
    report.check(app.pill_glance().is_none(), "pill shows nothing beside the time when off", String::new());
    app.settings.pill_module = PillModule::Water;
    app.settings.hidden_panels.retain(|t| t != "Water");
    let ring = matches!(app.pill_glance(), Some(crate::modules::Glance::Ring(_)));
    report.check(ring, "pill shows the water ring", format!("{:?}", app.pill_glance()));
    app.settings.hidden_panels.push("Water".into());
    report.check(app.pill_glance().is_none(), "pill drops a switched-off module", String::new());
    (app.settings.pill_module, app.settings.hidden_panels) = (chosen, hidden);
    app.settings.style = NotchStyle::Minimal;
    settle(app);
    report.check(app.float_gap == 0.0, "triangle stays on the edge", format!("gap {:.1}", app.float_gap));
}

fn panels(app: &mut App, report: &mut Report) {
    close(app);
    app.settings.style = NotchStyle::Minimal;
    // Draw every panel, including the ones that start switched off.
    let hidden = std::mem::take(&mut app.settings.hidden_panels);
    let extra = app.settings.extra.clone();
    for i in 0..app.modules.len() {
        if app.modules[i].opt_in() {
            app.settings.extra.insert(super::opt_in_key(app.modules[i].title()), "1".into());
        }
    }
    app.place();
    for i in app.tabs() {
        app.open = true;
        app.tab = i;
        app.switch.shown = i;
        app.switch.at = -10.0;
        let (ok, covered, bright, size) = settle(app);
        let own_hits = app.hits.iter().filter(|h| h.module == i).count();
        let title = app.modules[i].title();
        report.check(ok && bright > 300, &format!("panel {title}"), format!("{:.0}x{:.0}, {covered} px, {bright} bright, {own_hits} controls", size.0, size.1));
        let state = app.modules[i].debug_state();
        if !state.is_empty() {
            report.info(format!("{title}: {state}"));
        }
        let tabs_in_bar = app.hits.iter().filter(|h| h.module == OWNER_APP && (h.id as usize) < app.modules.len()).count();
        report.check(tabs_in_bar == app.tabs().len(), &format!("tab bar with {title} open"), format!("{tabs_in_bar} tabs"));
    }
    app.settings.hidden_panels = hidden;
    app.settings.extra = extra;
    close(app);
}

fn reminders(app: &mut App, report: &mut Report) {
    for style in NotificationStyle::ALL {
        close(app);
        app.preview_notification(style);
        app.frame();
        let showing = app.mode() == Mode::Reminder && app.reminder_style() == Some(style);
        let (ok, covered, bright, size) = settle(app);
        report.check(showing && ok && covered > 100, &format!("reminder {style:?}"), format!("{:.0}x{:.0}, {covered} px, {bright} bright", size.0, size.1));
        report.check(app.edge() == Edge::Top, &format!("reminder {style:?} comes from the top"), app.edge().key());
        if style == NotificationStyle::TimeCapsule {
            report.check(app.float_target() > 0.0, "time capsule drops off the edge", format!("{:.0}", app.float_target()));
        }
        if style == NotificationStyle::Indicator {
            report.check(app.float_target() == 0.0, "bell stays joined to the edge", format!("{:.0}", app.float_target()));
        }
    }
    close(app);
    app.place();
}

/// Every reminder style carries its "going to pray" button, waits for it,
/// and leaves once it is pressed.
fn prompts(app: &mut App, report: &mut Report) {
    for style in NotificationStyle::ALL {
        close(app);
        app.clock = None;
        app.preview_notification(style);
        app.frame();
        let start = app.now();
        app.clock = Some(start + 2.0);
        app.frame();
        settle(app);
        let button = app.hits.iter().find(|h| h.module == OWNER_TOAST && h.id == ID_ACK).map(|h| h.rect);
        report.check(
            button.is_some_and(|r| r.h >= 28.0 && r.w >= 100.0),
            &format!("reminder {style:?} has its going-to-pray button"),
            button.map_or("none".into(), |r| format!("{:.0}x{:.0}", r.w, r.h)),
        );
        app.clock = Some(start + 20.0);
        app.frame();
        report.check(app.showing.is_some(), &format!("reminder {style:?} waits for its button"), "");
        app.click_toast(ID_ACK);
        report.check(app.showing.as_ref().is_some_and(|s| s.acked), &format!("reminder {style:?} takes the button"), "");
        app.clock = Some(start + 20.8);
        app.frame();
        report.check(app.showing.is_none(), &format!("reminder {style:?} leaves after the button"), "");
    }
    app.clock = None;
    close(app);
    app.place();
}

/// Open and close the notch on a fixed 60 fps clock. Returns one row per
/// frame: (seconds, width, height, bright pixels).
fn play_hover(app: &mut App, style: NotchStyle, mut each: impl FnMut(&mut App, usize)) -> Vec<(f64, f32, f32, usize)> {
    close(app);
    app.settings.style = style;
    app.settings.edge = Edge::Top;
    app.place();
    let t0 = 1000.0;
    app.clock = Some(t0);
    app.last_frame = t0;
    app.mode_at = t0 - 10.0;
    settle(app);
    app.shown_mode = Mode::Resting;
    let mut rows = Vec::new();
    for k in 0..90 {
        if k == 1 {
            app.open_from_hover();
        }
        if k == 46 {
            app.open = false;
        }
        let t = t0 + k as f64 / 60.0;
        app.clock = Some(t);
        app.frame();
        rows.push((t - t0, app.size.0, app.size.1, app.gfx.bright()));
        each(app, k);
    }
    app.clock = None;
    close(app);
    rows
}

/// Opening never dims the content once it has started to show (it used to
/// dip as the shape overshot), and the shape never grows past its target.
fn motion(app: &mut App, report: &mut Report) {
    for style in [NotchStyle::Minimal, NotchStyle::Pill] {
        let rows = play_hover(app, style, |_, _| {});
        // From when the panel's own content starts to show.
        let opening = &rows[8..46];
        let peak = opening.iter().map(|r| r.3).max().unwrap_or(0);
        let mut dips = 0;
        let mut best = 0usize;
        for row in opening {
            // A drop of more than a tenth from the best so far is a flicker.
            if best > 200 && row.3 * 10 < best * 9 {
                dips += 1;
            }
            best = best.max(row.3);
        }
        let target = rows[44];
        let grew_past = opening.iter().any(|r| r.1 > target.1 + 0.5 || r.2 > target.2 + 0.5);
        report.check(
            dips == 0 && peak > 300,
            &format!("opening the {} notch fades in without flicker", style.key()),
            format!("{dips} dips, peak {peak} bright px"),
        );
        report.check(
            !grew_past,
            &format!("opening the {} notch does not overshoot", style.key()),
            format!("settles at {:.0}x{:.0}", target.1, target.2),
        );
    }
}

fn toast(app: &mut App, report: &mut Report) {
    close(app);
    let toast = crate::modules::Toast::new("selftest", crate::gfx::glyph::DROP, crate::gfx::col::BLUE, "Time for some water", "250 ml to go today").action("Skip", 1).action("Drank", 2).primary(1);
    app.push_toast(toast);
    app.frame();
    let (ok, covered, bright, size) = settle(app);
    let buttons = app.hits.iter().filter(|h| h.module == super::OWNER_TOAST).count();
    report.check(ok && bright > 200 && buttons == 2, "toast with two buttons", format!("{:.0}x{:.0}, {covered} px, {buttons} buttons", size.0, size.1));
    close(app);
}

fn settings_pages(app: &mut App, report: &mut Report) {
    let model = app.settings_model();
    for page in Page::ALL {
        match SettingsWindow::offscreen(page, 1.0) {
            Ok(mut window) => {
                window.render(&model);
                window.finish_offscreen();
                let px = window.pixels();
                let lit = px.chunks_exact(4).filter(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]) > 400).count();
                report.check(lit > 500, &format!("settings page {}", page.label()), format!("{lit} bright px"));
            }
            Err(e) => report.check(false, &format!("settings page {}", page.label()), e),
        }
    }
}

fn sounds(report: &mut Report) {
    for s in crate::store::Sound::ALL {
        let ok = match crate::sound::wav(s) {
            Some(bytes) => bytes.starts_with(b"RIFF") && bytes.len() > 1000,
            None => s == crate::store::Sound::Off || s == crate::store::Sound::Windows,
        };
        report.check(ok, &format!("sound {}", s.label()), "");
    }
    let adhan = crate::sound::adhan_bytes();
    report.check(adhan > 100_000, "adhan is bundled", format!("{adhan} bytes"));
}

pub fn selftest() -> String {
    let mut report = Report::default();
    let ran = with_app(|app| {
        let saved = app.settings.clone();
        match app.gfx.brand_fonts() {
            Some((heading, body)) => report.info(format!("fonts: {heading} / {body}")),
            None => report.check(false, "brand fonts load", "fell back to Segoe UI"),
        }
        resting_styles(app, &mut report);
        panels(app, &mut report);
        reminders(app, &mut report);
        prompts(app, &mut report);
        motion(app, &mut report);
        toast(app, &mut report);
        settings_pages(app, &mut report);
        app.settings = saved;
    });
    if ran.is_none() {
        report.check(false, "notch created", "the app did not start");
    }
    sounds(&mut report);
    let summary = if report.failed == 0 { "all checks passed".to_owned() } else { format!("{} checks failed", report.failed) };
    format!("Waqt {} self-test: {summary}\n{}", crate::identity::VERSION, report.text)
}

/// Write `w:u32 h:u32` and then premultiplied BGRA rows.
fn write_raw(px: &[u8], w: i32, h: i32, path: &Path) {
    let mut out = Vec::with_capacity(8 + px.len());
    out.extend_from_slice(&(w as u32).to_le_bytes());
    out.extend_from_slice(&(h as u32).to_le_bytes());
    out.extend_from_slice(px);
    let _ = std::fs::write(path, out);
}

fn render_page(window: &mut SettingsWindow, model: &crate::settings_window::Model, path: &Path) {
    window.render(model);
    window.finish_offscreen();
    let (w, h) = window.size_px();
    write_raw(&window.pixels(), w, h, path);
}

/// Contact sheets of the hover motions: every second frame of opening and
/// closing, cropped around the notch, four to a row; and their numbers.
pub fn render_motion(dir: &Path) -> String {
    let _ = std::fs::create_dir_all(dir);
    with_app(|app| {
        let mut log = String::new();
        for style in [NotchStyle::Minimal, NotchStyle::Pill] {
            let mut cells: Vec<(Vec<u8>, i32, i32)> = Vec::new();
            let rows = play_hover(app, style, |app, k| {
                if k % 2 == 0 {
                    let s = app.scale;
                    let (cw, ch) = ((560.0 * s) as i32, (270.0 * s) as i32);
                    let x0 = ((app.anchor - 280.0) * s).max(0.0) as i32;
                    let (pw, ph) = (app.gfx.pw, app.gfx.ph);
                    let px = app.gfx.pixels();
                    let mut cell = vec![0u8; (cw * ch * 4) as usize];
                    for y in 0..ch.min(ph) {
                        for x in 0..cw.min(pw - x0) {
                            let src = ((y * pw + x0 + x) * 4) as usize;
                            let dst = ((y * cw + x) * 4) as usize;
                            // On a mid-grey desktop, so the dark notch shows.
                            let a = px[src + 3] as u32;
                            for c in 0..3 {
                                cell[dst + c] = (px[src + c] as u32 + 0x58 * (255 - a) / 255) as u8;
                            }
                            cell[dst + 3] = 255;
                        }
                    }
                    cells.push((cell, cw, ch));
                }
            });
            let Some(&(_, cw, ch)) = cells.first() else { continue };
            let cols = 4;
            let lines = cells.len().div_ceil(cols) as i32;
            let (sw, sh) = (cw * cols as i32, ch * lines);
            let mut sheet = vec![0u8; (sw * sh * 4) as usize];
            for (i, (cell, _, _)) in cells.iter().enumerate() {
                let (ox, oy) = ((i % cols) as i32 * cw, (i / cols) as i32 * ch);
                for y in 0..ch {
                    let src = (y * cw * 4) as usize;
                    let dst = (((oy + y) * sw + ox) * 4) as usize;
                    sheet[dst..dst + (cw * 4) as usize].copy_from_slice(&cell[src..src + (cw * 4) as usize]);
                }
            }
            let name = format!("motion_{}", style.key());
            write_raw(&sheet, sw, sh, &dir.join(format!("{name}.raw")));
            let mut csv = String::from("seconds,width,height,bright\n");
            for (t, w, h, b) in rows {
                let _ = writeln!(csv, "{t:.3},{w:.1},{h:.1},{b}");
            }
            let _ = std::fs::write(dir.join(format!("{name}.csv")), csv);
            let _ = writeln!(log, "rendered {name}: {} frames", cells.len());
        }
        // Stills: each panel open, and each reminder style with its button.
        let crop = |app: &App| -> (Vec<u8>, i32, i32) {
            let s = app.scale;
            let (cw, ch) = ((640.0 * s) as i32, (320.0 * s) as i32);
            let x0 = ((app.anchor - 320.0) * s).max(0.0) as i32;
            let (pw, ph) = (app.gfx.pw, app.gfx.ph);
            let px = app.gfx.pixels();
            let mut cell = vec![0u8; (cw * ch * 4) as usize];
            for y in 0..ch.min(ph) {
                for x in 0..cw.min(pw - x0) {
                    let src = ((y * pw + x0 + x) * 4) as usize;
                    let dst = ((y * cw + x) * 4) as usize;
                    let a = px[src + 3] as u32;
                    for c in 0..3 {
                        cell[dst + c] = (px[src + c] as u32 + 0x58 * (255 - a) / 255) as u8;
                    }
                    cell[dst + 3] = 255;
                }
            }
            (cell, cw, ch)
        };
        let extra = app.settings.extra.clone();
        for i in 0..app.modules.len() {
            if app.modules[i].opt_in() {
                app.settings.extra.insert(super::opt_in_key(app.modules[i].title()), "1".into());
            }
        }
        close(app);
        app.settings.style = NotchStyle::Minimal;
        app.place();
        for i in app.tabs() {
            app.open = true;
            app.tab = i;
            app.switch.shown = i;
            app.switch.at = -10.0;
            app.mode_at = -10.0;
            settle(app);
            let (px, w, h) = crop(app);
            let name = format!("panel_{}", app.modules[i].title().to_lowercase().replace(' ', "_"));
            write_raw(&px, w, h, &dir.join(format!("{name}.raw")));
            let _ = writeln!(log, "rendered {name}");
        }
        app.settings.extra = extra;
        for style in NotificationStyle::ALL {
            close(app);
            app.clock = None;
            app.preview_notification(style);
            app.frame();
            let start = app.now();
            app.clock = Some(start + 2.5);
            app.mode_at = -10.0;
            app.frame();
            settle(app);
            let (px, w, h) = crop(app);
            let name = format!("reminder_{}", style.key());
            write_raw(&px, w, h, &dir.join(format!("{name}.raw")));
            let _ = writeln!(log, "rendered {name}");
        }
        app.clock = None;
        close(app);
        app.place();
        log
    })
    .unwrap_or_else(|| "the app did not start".into())
}

pub fn render_settings(dir: &Path) -> String {
    let _ = std::fs::create_dir_all(dir);
    with_app(|app| {
        let mut log = String::new();
        let model = app.settings_model();
        for page in Page::ALL {
            let name = page.slug();
            match SettingsWindow::offscreen(page, 2.0) {
                Ok(mut window) => {
                    render_page(&mut window, &model, &dir.join(format!("settings_{name}.raw")));
                    if window.scroll_to_end() {
                        render_page(&mut window, &model, &dir.join(format!("settings_{name}_end.raw")));
                    }
                    let _ = writeln!(log, "rendered {}", page.label());
                }
                Err(e) => {
                    let _ = writeln!(log, "FAIL {}: {e}", page.label());
                }
            }
        }
        for (name, px, w, h) in SettingsWindow::dock_demos(&model, 2.0) {
            write_raw(&px, w, h, &dir.join(format!("{name}.raw")));
            let _ = writeln!(log, "rendered {name}");
        }
        log
    })
    .unwrap_or_else(|| "the app did not start".into())
}

pub fn render_onboarding(dir: &Path) -> String {
    let _ = std::fs::create_dir_all(dir);
    with_app(|app| {
        let mut log = String::new();
        let seed = app.onboarding_seed();
        for (name, px, w, h) in crate::onboarding_window::renders(&seed, 2.0) {
            write_raw(&px, w, h, &dir.join(format!("{name}.raw")));
            let _ = writeln!(log, "rendered {name}");
        }
        log
    })
    .unwrap_or_else(|| "the app did not start".into())
}
