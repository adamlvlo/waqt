//! Media: whatever is playing on this PC (Spotify, a browser tab,
//! the Media Player...), with its cover, a seek bar and playback controls.
//!
//! A worker thread talks to Windows' media sessions and keeps a snapshot
//! the panel reads; clicks become commands for the worker. Nothing here
//! goes online.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Sessions,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

use crate::modules::media_apps::{source_kind, Pick, Picker, SourceKind};
use windows::Media::{MediaPlaybackAutoRepeatMode, MediaPlaybackType};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::gfx::*;
use crate::modules::{Ctx, Glance, Module, Rel};
use crate::ui::Ui;

pub type Picture = Arc<(u32, u32, Vec<u8>)>;

const A_PLAY: u32 = 1;
const A_PREV: u32 = 2;
const A_NEXT: u32 = 3;
const A_SEEK: u32 = 4;
/// The cover: flip to the next app that is playing.
const A_SWITCH_APP: u32 = 6;
const A_SHUFFLE: u32 = 7;
const A_REPEAT: u32 = 8;
/// The accent when a cover has no colour of its own (or there is none).
const NEUTRAL_TINT: u32 = 0xD4D9D5;
const ART_PX: u32 = 160;

// Settings window actions (Settings > Modules > Media).
pub const A_TAB_WHILE_PLAYING: u32 = 20;
pub const A_TAB_ALWAYS: u32 = 21;
pub const A_SEEK_LEFT: u32 = 22;
pub const A_SEEK_LENGTH: u32 = 23;
pub const A_SWITCH_ON_START: u32 = 24;
pub const A_ADHAN_PAUSE: u32 = 27;
pub const A_ADHAN_RESUME: u32 = 28;
/// One per source app, in the order they first played.
pub const A_SOURCE: u32 = 100;

const FILE: &str = "media.txt";
/// "While playing": the tab stays this long after playback stops.
const TAB_LINGER: Duration = Duration::from_secs(5 * 60);

/// The Media module's preferences (media.txt).
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// Show the tab even when nothing has played for a while.
    pub tab_always: bool,
    /// The seek bar's right label counts down what is left of the song.
    pub seek_left: bool,
    /// Bring the open notch to Media when a new song starts.
    pub switch_on_start: bool,
    /// Pause playback while the adhan plays.
    pub adhan_pause: bool,
    /// Play again once the adhan has ended (after pausing for it).
    pub adhan_resume: bool,
    /// Every app that has played on this PC (its AppUserModelID), in the
    /// order they first played.
    pub sources: Vec<String>,
    /// The sources the user switched off.
    pub blocked: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs { tab_always: true, seek_left: true, switch_on_start: false, adhan_pause: true, adhan_resume: true, sources: Vec::new(), blocked: Vec::new() }
    }
}

impl Prefs {
    pub fn load() -> Prefs {
        Prefs::from_text(&crate::store::read(FILE))
    }

    fn from_text(text: &str) -> Prefs {
        let mut prefs = Prefs::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let (key, value) = (key.trim(), value.trim());
            let on = value == "1";
            match key {
                "tab" => prefs.tab_always = value == "always",
                "seek" => prefs.seek_left = value != "length",
                "switch_on_start" => prefs.switch_on_start = on,
                "adhan_pause" => prefs.adhan_pause = on,
                "adhan_resume" => prefs.adhan_resume = on,
                "source" if !value.is_empty() && !prefs.sources.iter().any(|s| s == value) => prefs.sources.push(value.to_owned()),
                "blocked" if !value.is_empty() && !prefs.blocked.iter().any(|s| s == value) => prefs.blocked.push(value.to_owned()),
                _ => {}
            }
        }
        prefs
    }

    fn to_text(&self) -> String {
        let mut text = format!(
            "tab={}\nseek={}\nswitch_on_start={}\nadhan_pause={}\nadhan_resume={}\n",
            if self.tab_always { "always" } else { "while_playing" },
            if self.seek_left { "left" } else { "length" },
            u8::from(self.switch_on_start),
            u8::from(self.adhan_pause),
            u8::from(self.adhan_resume),
        );
        for source in &self.sources {
            text += &format!("source={source}\n");
        }
        for source in &self.blocked {
            text += &format!("blocked={source}\n");
        }
        text
    }

    fn save(&self) {
        crate::store::write(FILE, &self.to_text());
    }

    pub fn allowed(&self, source: &str) -> bool {
        !self.blocked.iter().any(|b| b == source)
    }
}

/// One app on the Sources list.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceView {
    pub name: String,
    /// A line under the name, for apps that need one (browsers).
    pub hint: &'static str,
    /// The letter on its tile and the tile's colour.
    pub letter: char,
    pub tile: u32,
    pub on: bool,
}

/// What the settings window shows.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaView {
    pub tab_always: bool,
    pub seek_left: bool,
    pub switch_on_start: bool,
    pub adhan_pause: bool,
    pub adhan_resume: bool,
    pub sources: Vec<SourceView>,
}

/// A readable name for a media source's AppUserModelID, with a hint and
/// tile colour for the apps Waqt knows.
pub fn source_info(aumid: &str) -> (String, &'static str, u32) {
    source_info_named(aumid, crate::modules::media_apps::app_display_name(aumid).as_deref())
}

/// `source_info` with the name Windows shows for the app, if it has one.
fn source_info_named(aumid: &str, display: Option<&str>) -> (String, &'static str, u32) {
    use crate::modules::media_apps::{is_browser_name, is_firefox_family_id};
    const BROWSER: &str = "Tabs playing video or audio";
    let id = aumid.to_ascii_lowercase();
    let known: &[(&str, &str, &str, u32)] = &[
        ("spotify", "Spotify", "", 0x1ED760),
        ("msedge", "Microsoft Edge", BROWSER, 0x3A8FD8),
        ("chrome", "Google Chrome", BROWSER, 0xF2B233),
        ("308046b0af4a39cb", "Firefox", BROWSER, 0xFF7139),
        ("firefox", "Firefox", BROWSER, 0xFF7139),
        ("brave", "Brave", BROWSER, 0xFB542B),
        ("opera", "Opera", BROWSER, 0xFF1B2D),
        ("vivaldi", "Vivaldi", BROWSER, 0xEF3939),
        ("zunemusic", "Media Player", "", 0xE8EAE8),
        ("zunevideo", "Films & TV", "", 0xE8EAE8),
        ("applemusic", "Apple Music", "", 0xFA2D48),
        ("itunes", "iTunes", "", 0xFA2D48),
        ("tidal", "TIDAL", "", 0xE8EAE8),
        ("deezer", "Deezer", "", 0xA238FF),
        ("amazonmusic", "Amazon Music", "", 0x25D1DA),
        ("vlc", "VLC", "", 0xFF8800),
        ("foobar2000", "foobar2000", "", 0xE8EAE8),
        ("musicbee", "MusicBee", "", 0xF5C518),
        ("aimp", "AIMP", "", 0xF57C00),
        ("discord", "Discord", "", 0x5865F2),
        ("youtube", "YouTube Music", "", 0xFF0000),
    ];
    if let Some((_, name, hint, tile)) = known.iter().find(|(key, ..)| id.contains(key)) {
        return ((*name).to_owned(), hint, *tile);
    }
    // Firefox's forks (Zen, LibreWolf...) use a hash as their ID: their
    // name comes from Windows instead.
    let browser = is_firefox_family_id(aumid) || display.is_some_and(is_browser_name);
    let (hint, tile) = if browser { (BROWSER, 0xFF7139) } else { ("", 0x2A312B) };
    if let Some(name) = display {
        return (name.chars().take(40).collect(), hint, tile);
    }
    if browser {
        return ("Firefox-based browser".into(), hint, tile);
    }
    // A packaged app (Publisher.App_hash!App) or an exe name (app.exe).
    let base = aumid.split('!').next().unwrap_or(aumid);
    let base = base.split('_').next().unwrap_or(base);
    let base = base.strip_suffix(".exe").or_else(|| base.strip_suffix(".EXE")).unwrap_or(base);
    let base = base.rsplit(['.', '\\', '/']).next().unwrap_or(base).trim();
    let mut name: String = base.chars().take(40).collect();
    if name.is_empty() {
        name = "Unknown app".into();
    }
    if let Some(first) = name.chars().next() {
        let upper: String = first.to_uppercase().collect();
        name.replace_range(..first.len_utf8(), &upper);
    }
    (name, "", 0x2A312B)
}

/// The playing track as last read.
#[derive(Clone, Default)]
struct Track {
    title: String,
    artist: String,
    album: String,
    playing: bool,
    /// Seconds into the track when `read_at` was taken, and its length.
    position: f64,
    length: f64,
    read_at: Option<Instant>,
    art: Option<Picture>,
    /// Changes whenever the cover changes.
    art_id: u64,
    /// The cover's own colour, made to read on black (0xRRGGBB).
    tint: Option<u32>,
    /// Shuffle and repeat, for music apps that offer them (None hides
    /// the button).
    shuffle: Option<bool>,
    repeat: Option<Repeat>,
}

/// A music app's repeat mode; clicking steps Off, All, One, Off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
}

impl Track {
    fn present(&self) -> bool {
        !self.title.is_empty()
    }

    /// The position now, running on from the last reading while playing.
    fn position_now(&self) -> f64 {
        let since = match (self.playing, self.read_at) {
            (true, Some(at)) => at.elapsed().as_secs_f64(),
            _ => 0.0,
        };
        let now = self.position + since;
        if self.length > 0.0 {
            now.min(self.length)
        } else {
            now
        }
    }

    fn same_song(&self, other: &Track) -> bool {
        self.title == other.title && self.artist == other.artist
    }
}

enum Command {
    PlayPause,
    Play,
    Pause,
    Previous,
    Next,
    Seek(f64),
    Shuffle(bool),
    Repeat(Repeat),
    /// Show the next app that is playing (handled by the worker itself).
    ShowNext,
}

#[derive(Default)]
struct Shared {
    track: Track,
    /// Sources the user switched off: the worker skips their sessions.
    blocked: Vec<String>,
    /// Every source app Windows reports, as the worker last saw them.
    seen: Vec<String>,
    /// The worker found a source it had not reported before.
    seen_new: bool,
    /// The apps the cover can flip between (see `media_apps::switch_list`)
    /// and the one shown.
    apps: Vec<String>,
    shown: String,
}

pub struct Media {
    shared: Arc<Mutex<Shared>>,
    commands: Sender<Command>,
    /// Cached cover bitmap: (art id, gfx generation).
    cover: Option<(u64, u32, windows::Win32::Graphics::Direct2D::ID2D1Bitmap)>,
    prefs: Prefs,
    /// When something last played (for "While playing").
    last_played: Option<Instant>,
    /// The song seen at the last tick (title, artist).
    last_song: (String, String),
    /// Playback was paused for the adhan and may be resumed after it.
    paused_for_adhan: bool,
    /// The seek bar as drawn: where it is being dragged to (0..1), a seek
    /// sent but not yet confirmed (seconds, when), and the eased position
    /// and thickness it shows, so the diamond glides instead of jumping.
    scrub: Option<f32>,
    held: Option<(f64, Instant)>,
    bar: SeekBar,
}

/// The seek bar's animation state.
#[derive(Default)]
struct SeekBar {
    frac: f32,
    thick: f32,
    at: f64,
    song: String,
    moving: bool,
}

impl SeekBar {
    /// Ease toward `frac` and `thick` (critically damped, no overshoot);
    /// follow 1:1 while dragged and snap when the song changes.
    fn step(&mut self, t: f64, song: &str, frac: f32, thick: f32, dragged: bool) {
        let dt = (t - self.at).clamp(0.0, 0.1) as f32;
        self.at = t;
        let k = 1.0 - (-dt * 16.0).exp();
        if dragged || self.song != song || self.thick == 0.0 {
            self.frac = frac;
            self.song = song.to_owned();
        } else {
            self.frac += (frac - self.frac) * k;
        }
        self.thick = if self.thick == 0.0 { thick } else { self.thick + (thick - self.thick) * k };
        self.moving = (frac - self.frac).abs() > 0.001 || (thick - self.thick).abs() > 0.02;
    }
}

/// The track's artists for the line under the title: whole names only,
/// cut with an ellipsis once they pass `max` characters, so a long
/// feature list never pushes the panel out of shape.
fn artists_line(artist: &str, max: usize) -> String {
    let artist = artist.trim();
    if artist.chars().count() <= max {
        return artist.to_owned();
    }
    let mut out = String::new();
    for name in artist.split_inclusive([',', '&', ';', '/']) {
        if out.chars().count() + name.trim_end_matches([',', '&', ';', '/']).trim_end().chars().count() > max {
            break;
        }
        out.push_str(name);
    }
    let out = out.trim_end_matches([',', '&', ';', '/', ' ']).trim();
    if out.is_empty() {
        // One very long name: cut it at a character.
        let cut: String = artist.chars().take(max.saturating_sub(1)).collect();
        return format!("{}\u{2026}", cut.trim_end());
    }
    format!("{out}\u{2026}")
}

impl Media {
    pub fn new(hwnd: HWND) -> Media {
        let prefs = Prefs::load();
        let shared = Arc::new(Mutex::new(Shared { blocked: prefs.blocked.clone(), ..Shared::default() }));
        let (commands, inbox) = channel();
        let worker_shared = shared.clone();
        let notify = hwnd.0 as isize;
        let _ = std::thread::Builder::new().name("now-playing".into()).spawn(move || worker(worker_shared, inbox, notify));
        Media { shared, commands, cover: None, prefs, last_played: None, last_song: Default::default(), paused_for_adhan: false, scrub: None, held: None, bar: SeekBar::default() }
    }

    /// What the settings window shows.
    pub fn view(&self) -> MediaView {
        let p = &self.prefs;
        let sources = p
            .sources
            .iter()
            .map(|id| {
                let (name, hint, tile) = source_info(id);
                let letter = name.chars().next().map(|c| c.to_ascii_uppercase()).unwrap_or('?');
                SourceView { name, hint, letter, tile, on: p.allowed(id) }
            })
            .collect();
        MediaView { tab_always: p.tab_always, seek_left: p.seek_left, switch_on_start: p.switch_on_start,
            adhan_pause: p.adhan_pause,
            adhan_resume: p.adhan_resume,
            sources,
        }
    }

    /// Hand the worker the sources the user switched off.
    fn sync_blocked(&mut self) {
        if let Ok(mut s) = self.shared.lock() {
            s.blocked = self.prefs.blocked.clone();
        }
    }

    /// Pause what plays when the adhan starts; play it again once the
    /// adhan has ended, if the user wants that.
    fn adhan_pause(&mut self, track: &Track, adhan: bool) {
        if let Some(command) = adhan_step(&self.prefs, track.playing && track.present(), adhan, &mut self.paused_for_adhan) {
            self.send(command);
        }
    }

    /// A settings window action; true if it was one.
    fn settings_action(&mut self, id: u32) -> bool {
        let p = &mut self.prefs;
        match id {
            A_TAB_WHILE_PLAYING => p.tab_always = false,
            A_TAB_ALWAYS => p.tab_always = true,
            A_SEEK_LEFT => p.seek_left = true,
            A_SEEK_LENGTH => p.seek_left = false,
            A_SWITCH_ON_START => p.switch_on_start = !p.switch_on_start,
            A_ADHAN_PAUSE => p.adhan_pause = !p.adhan_pause,
            A_ADHAN_RESUME => p.adhan_resume = !p.adhan_resume,
            _ if (A_SOURCE..A_SOURCE + p.sources.len() as u32).contains(&id) => {
                let source = p.sources[(id - A_SOURCE) as usize].clone();
                if p.allowed(&source) {
                    p.blocked.push(source);
                } else {
                    p.blocked.retain(|b| *b != source);
                }
            }
            _ => return false,
        }
        self.prefs.save();
        self.sync_blocked();
        true
    }

    /// The position the seek bar shows: under the finger while dragged,
    /// then the seek just sent until the player confirms it.
    fn shown_position(&mut self, track: &Track) -> f64 {
        if let Some(rel) = self.scrub {
            return track.length * f64::from(rel);
        }
        if let Some((to, at)) = self.held {
            let confirmed = track.read_at.is_some_and(|read| read > at + Duration::from_millis(400));
            if !confirmed && at.elapsed() < Duration::from_secs(3) {
                let run = if track.playing { at.elapsed().as_secs_f64() } else { 0.0 };
                return (to + run).min(track.length);
            }
            self.held = None;
        }
        track.position_now()
    }

    fn track(&self) -> Track {
        self.shared.lock().map(|s| s.track.clone()).unwrap_or_default()
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    fn cover_bitmap(&mut self, ui: &mut Ui, track: &Track) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap> {
        let art = track.art.as_ref()?;
        if let Some((id, generation, bitmap)) = &self.cover {
            if *id == track.art_id && *generation == ui.gen {
                return Some(bitmap.clone());
            }
        }
        let bitmap = ui.make_bitmap(art.0, art.1, &art.2)?;
        self.cover = Some((track.art_id, ui.gen, bitmap.clone()));
        Some(bitmap)
    }
}

/// One dot per app playing, under the cover: white for the one shown.
fn draw_dots(ui: &mut Ui, cx: f32, cy: f32, count: usize, at: usize) {
    const GAP: f32 = 10.0;
    let left = cx - GAP * (count - 1) as f32 / 2.0;
    for i in 0..count {
        let ink = if i == at { col::TEXT } else { col::TEXT.with_a(0.3) };
        ui.circle(left + GAP * i as f32, cy, 2.5, ink);
    }
}

/// What to do about playback as the adhan starts and ends.
fn adhan_step(prefs: &Prefs, playing: bool, adhan: bool, paused: &mut bool) -> Option<Command> {
    if adhan {
        if prefs.adhan_pause && playing && !*paused {
            *paused = true;
            return Some(Command::Pause);
        }
    } else if std::mem::take(paused) && prefs.adhan_resume && !playing {
        return Some(Command::Play);
    }
    None
}

fn clock(secs: f64) -> String {
    let secs = secs.max(0.0) as u64;
    format!("{}:{:02}", secs / 60, secs % 60)
}

impl Module for Media {
    fn title(&self) -> &'static str {
        "Media"
    }

    fn icon(&self) -> &'static str {
        glyph::MEDIA
    }

    fn accent(&self) -> Color {
        col::GREEN
    }

    fn tab_tint(&self) -> Option<Color> {
        Some(hex(self.shared.lock().ok().and_then(|s| s.track.tint).unwrap_or(NEUTRAL_TINT)))
    }

    fn glance(&self) -> Option<Glance> {
        self.shared.lock().is_ok_and(|s| s.track.playing && s.track.present()).then_some(Glance::Bars)
    }

    fn animating(&self) -> bool {
        self.bar.moving || self.scrub.is_some() || self.shared.lock().is_ok_and(|s| s.track.playing && s.track.present())
    }

    fn scrub(&mut self, id: u32, rel: f32, done: bool) -> bool {
        let length = self.track().length;
        if id != A_SEEK || length <= 0.0 {
            return false;
        }
        if done {
            self.scrub = None;
            let to = length * f64::from(rel);
            self.held = Some((to, Instant::now()));
            self.send(Command::Seek(to));
        } else {
            self.scrub = Some(rel);
        }
        true
    }

    fn draw(&mut self, ui: &mut Ui, r: Rect) {
        let track = self.track();
        if !track.present() {
            ui.empty_state(r, "Nothing playing", "Play something in any app and it shows up here");
            let play = r.centered(40.0, 40.0);
            ui.icon_btn(Rect::new(play.x, r.b() - 44.0, 40.0, 40.0), glyph::PLAY, A_PLAY, 15.0, col::TEXT, Some(col::BTN), "Play");
            return;
        }
        let (apps, shown) = self.shared.lock().map(|s| (s.apps.clone(), s.shown.clone())).unwrap_or_default();
        let at = apps.iter().position(|a| *a == shown).filter(|_| apps.len() > 1);
        let tint = hex(track.tint.unwrap_or(NEUTRAL_TINT));
        let (x, y) = (r.x, r.y);

        // Cover on the left; the dots under it say which app is shown.
        let art_box = Rect::new(x, y + 4.0, 136.0, 136.0);
        match self.cover_bitmap(ui, &track) {
            Some(bitmap) => ui.image_rr(&bitmap, art_box, 12.0),
            None => {
                ui.fill_rr(art_box, 12.0, col::SURFACE_ACTIVE);
                ui.icon(glyph::MEDIA, art_box, 28.0, col::FAINT);
            }
        }
        if let Some(at) = at {
            if ui.hovered(art_box) {
                ui.fill_rr(art_box, 12.0, col::TEXT.with_a(0.08));
            }
            ui.hit_tip(art_box, A_SWITCH_APP, "Show the next app playing");
            draw_dots(ui, art_box.cx(), art_box.b() + 15.0, apps.len(), at);
        }

        // Title, then artist, album and app on one quieter line. The
        // column keeps its width with or without shuffle and repeat, so
        // nothing moves when the cover flips to another app.
        let column = Rect::new(x + 156.0, y, 316.0, r.h);
        ui.heading(&track.title, Rect::new(column.x, y + 8.0, column.w, 24.0), 18.0, col::TEXT, Align::Left);
        let app = if shown.is_empty() { String::new() } else { source_info(&shown).0 };
        let artists = artists_line(&track.artist, 36);
        let byline = [artists.as_str(), app.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" \u{00B7} ");
        ui.text(&byline, Rect::new(column.x, y + 34.0, column.w, 20.0), 13.0, col::DIM, Weight::Regular, Align::Left);

        // The seek bar: rounded, thickening under the pointer, with the
        // diamond from the Waqt mark riding on it, all in the cover's colour.
        let position = self.shown_position(&track);
        if track.length > 0.0 {
            let target = (position / track.length).clamp(0.0, 1.0) as f32;
            let bar = Rect::new(column.x, y + 78.0, column.w, 4.0);
            let grab = bar.inset_xy(0.0, -8.0);
            let hot = self.scrub.is_some() || ui.hovered(grab);
            let t = ui.t;
            self.bar.step(t, &track.title, target, if hot { 6.0 } else { 4.0 }, self.scrub.is_some());
            let (frac, thick) = (self.bar.frac, self.bar.thick);
            let track_r = Rect::new(bar.x, bar.cy() - thick / 2.0, bar.w, thick);
            ui.fill_rr(track_r, thick / 2.0, col::TEXT.with_a(0.12));
            if frac > 0.0 {
                ui.fill_rr(Rect::new(track_r.x, track_r.y, (track_r.w * frac).max(thick), thick), thick / 2.0, tint);
            }
            ui.hit(grab, A_SEEK);
            // The diamond grows with the bar while it is held or hovered.
            let half = 2.0 + thick;
            let (cx, cy) = (bar.x + bar.w * frac, bar.cy());
            ui.g.set_rotation(cx, cy, std::f32::consts::FRAC_PI_4, 1.0);
            ui.fill_rr(Rect::new(cx - half, cy - half, half * 2.0, half * 2.0), half * 0.5, tint);
            ui.g.reset_rotation();
            let times = Rect::new(column.x, y + 92.0, column.w, 16.0);
            let elapsed_ink = if hot { col::TEXT } else { col::FAINT };
            ui.text(&clock(position), times, 12.0, elapsed_ink, Weight::Regular, Align::Left);
            let right = if self.prefs.seek_left { format!("-{}", clock(track.length - position)) } else { clock(track.length) };
            ui.text(&right, times, 12.0, col::FAINT, Weight::Regular, Align::Right);
        }

        // Transport, centred under the column; play in the cover's colour.
        let cx = column.cx();
        let ink = hex(0x000000);
        ui.icon_btn(Rect::new(cx - 64.0, y + 124.0, 36.0, 36.0), glyph::PREV, A_PREV, 14.0, col::TEXT, None, "Previous");
        let (icon, tip) = if track.playing { (glyph::PAUSE, "Pause") } else { (glyph::PLAY, "Play") };
        ui.icon_btn(Rect::new(cx - 20.0, y + 122.0, 40.0, 40.0), icon, A_PLAY, 15.0, ink, Some(tint), tip);
        ui.icon_btn(Rect::new(cx + 28.0, y + 124.0, 36.0, 36.0), glyph::NEXT, A_NEXT, 14.0, col::TEXT, None, "Next");

        // Shuffle and repeat, music apps only, in a column on the right.
        if track.shuffle.is_none() && track.repeat.is_none() {
            return;
        }
        ui.fill_rect(Rect::new(x + 484.0, y + 24.0, 1.0, 104.0), col::HAIRLINE);
        let toggle = |ui: &mut Ui, top: f32, glyph: &str, on: bool, id: u32, tip: &'static str| {
            let cell = Rect::new(x + 492.0, y + top, 32.0, 32.0);
            ui.icon_btn(cell, glyph, id, 14.0, if on { tint } else { col::FAINT }, None, tip);
            if on {
                ui.circle(cell.cx(), cell.b() + 2.0, 2.0, tint);
            }
        };
        if let Some(on) = track.shuffle {
            toggle(ui, 32.0, glyph::SHUFFLE, on, A_SHUFFLE, if on { "Turn shuffle off" } else { "Shuffle" });
        }
        if let Some(mode) = track.repeat {
            let (glyph, tip) = match mode {
                Repeat::Off => (glyph::REPEAT_ALL, "Repeat"),
                Repeat::All => (glyph::REPEAT_ALL, "Repeat this song"),
                Repeat::One => (glyph::REPEAT_ONE, "Turn repeat off"),
            };
            toggle(ui, 92.0, glyph, mode != Repeat::Off, A_REPEAT, tip);
        }
    }

    fn as_media(&mut self) -> Option<&mut Media> {
        Some(self)
    }

    fn tab_wanted(&self) -> bool {
        self.prefs.tab_always || self.animating() || self.last_played.is_some_and(|at| at.elapsed() < TAB_LINGER)
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        let (track, seen) = {
            let Ok(mut s) = self.shared.lock() else { return };
            let seen = std::mem::take(&mut s.seen_new).then(|| s.seen.clone());
            (s.track.clone(), seen)
        };
        // Remember every app Windows has reported as a media source.
        if let Some(seen) = seen {
            let mut added = false;
            for id in seen {
                if !self.prefs.sources.contains(&id) {
                    self.prefs.sources.push(id);
                    added = true;
                }
            }
            if added {
                self.prefs.save();
            }
        }
        self.adhan_pause(&track, crate::sound::adhan_active());
        if track.playing && track.present() {
            self.last_played = Some(Instant::now());
        }
        let song = (track.title.clone(), track.artist.clone());
        if track.present() && song != self.last_song {
            self.last_song = song;
            if self.prefs.switch_on_start && track.playing && ctx.notch_open && !ctx.showing_my_tab() {
                ctx.switch_to_my_tab();
            }
        }
    }

    fn action(&mut self, id: u32, rel: Rel, _ctx: &mut Ctx) {
        if self.settings_action(id) {
            return;
        }
        match id {
            A_PLAY => self.send(Command::PlayPause),
            A_PREV => self.send(Command::Previous),
            A_SWITCH_APP => self.send(Command::ShowNext),
            A_SHUFFLE | A_REPEAT => {
                // Show the change at once; the worker's next read confirms it.
                let command = self.shared.lock().ok().and_then(|mut s| {
                    let t = &mut s.track;
                    if id == A_SHUFFLE {
                        t.shuffle = t.shuffle.map(|on| !on);
                        t.shuffle.map(Command::Shuffle)
                    } else {
                        t.repeat = t.repeat.map(Repeat::next);
                        t.repeat.map(Command::Repeat)
                    }
                });
                if let Some(command) = command {
                    self.send(command);
                }
            }
            A_NEXT => self.send(Command::Next),
            A_SEEK => {
                let length = self.track().length;
                if length > 0.0 {
                    self.send(Command::Seek(length * f64::from(rel.0.clamp(0.0, 1.0))));
                }
            }
            _ => {}
        }
    }

    fn debug_state(&self) -> String {
        let t = self.track();
        if t.present() {
            format!("{} by {} ({})", t.title, t.artist, if t.playing { "playing" } else { "paused" })
        } else {
            "nothing playing".into()
        }
    }
}

// ------------------------------------------------------------ worker

fn press_media_key(key: VIRTUAL_KEY) {
    let input = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } },
    };
    unsafe {
        SendInput(&[input(KEYBD_EVENT_FLAGS(0)), input(KEYEVENTF_KEYUP)], std::mem::size_of::<INPUT>() as i32);
    }
}

fn run(session: Option<&Session>, any_session: bool, command: Command) {
    let Some(s) = session else {
        if any_session {
            // Every session belongs to a switched-off source: leave them be.
            return;
        }
        // No session to talk to: the media keys still reach most players.
        match command {
            Command::PlayPause | Command::Play | Command::Pause => press_media_key(VK_MEDIA_PLAY_PAUSE),
            Command::Previous => press_media_key(VK_MEDIA_PREV_TRACK),
            Command::Next => press_media_key(VK_MEDIA_NEXT_TRACK),
            Command::Seek(_) | Command::Shuffle(_) | Command::Repeat(_) | Command::ShowNext => {}
        }
        return;
    };
    let _ = match command {
        Command::PlayPause => s.TryTogglePlayPauseAsync().and_then(|op| op.get()),
        Command::Play => s.TryPlayAsync().and_then(|op| op.get()),
        Command::Pause => s.TryPauseAsync().and_then(|op| op.get()),
        Command::Previous => s.TrySkipPreviousAsync().and_then(|op| op.get()),
        Command::Next => s.TrySkipNextAsync().and_then(|op| op.get()),
        Command::Seek(secs) => s.TryChangePlaybackPositionAsync((secs * 1e7) as i64).and_then(|op| op.get()),
        Command::Shuffle(on) => s.TryChangeShuffleActiveAsync(on).and_then(|op| op.get()),
        Command::Repeat(mode) => {
            let mode = match mode {
                Repeat::Off => MediaPlaybackAutoRepeatMode::None,
                Repeat::All => MediaPlaybackAutoRepeatMode::List,
                Repeat::One => MediaPlaybackAutoRepeatMode::Track,
            };
            s.TryChangeAutoRepeatModeAsync(mode).and_then(|op| op.get())
        }
        Command::ShowNext => return,
    };
}

/// The bytes behind a WinRT stream reference (the cover).
fn read_all(reference: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let stream = reference.OpenReadAsync().ok()?.get().ok()?;
    let size = u32::try_from(stream.Size().ok()?).ok()?.min(16 << 20);
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    reader.LoadAsync(size).ok()?.get().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

/// Decode an image and scale it to `px` square, premultiplied BGRA.
fn decode_square(bytes: &[u8], px: u32) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, px, px, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut pixels = vec![0u8; (px * px * 4) as usize];
        converter.CopyPixels(std::ptr::null(), px * 4, &mut pixels).ok()?;
        Some((px, px, pixels))
    }
}

/// The cover's main colour, lifted so it reads on the black notch and
/// keeps black glyphs legible on it: the most common vivid hue, averaged,
/// with its lightness held between 62% and 76%. Greyscale covers get a
/// quiet light grey. `pixels` is premultiplied BGRA.
fn cover_tint(pixels: &[u8]) -> u32 {
    const BINS: usize = 12;
    let mut bins = [[0.0f64; 4]; BINS];
    let mut sampled = 0.0;
    for px in pixels.chunks_exact(4).step_by(3) {
        if px[3] < 200 {
            continue;
        }
        sampled += 1.0;
        let (r, g, b) = (f64::from(px[2]) / 255.0, f64::from(px[1]) / 255.0, f64::from(px[0]) / 255.0);
        let (h, s, l) = to_hsl(r, g, b);
        if s < 0.2 || !(0.15..=0.9).contains(&l) {
            continue;
        }
        // Vivid, mid-light pixels count most.
        let w = s * (1.0 - (2.0 * l - 1.0).abs());
        let bin = &mut bins[((h * BINS as f64) as usize).min(BINS - 1)];
        bin[0] += w;
        bin[1] += r * w;
        bin[2] += g * w;
        bin[3] += b * w;
    }
    let best = bins.iter().max_by(|a, b| a[0].total_cmp(&b[0])).copied().unwrap_or_default();
    // Too little colour to call it the cover's: stay neutral.
    if sampled == 0.0 || best[0] < sampled * 0.03 {
        return NEUTRAL_TINT;
    }
    let (h, s, l) = to_hsl(best[1] / best[0], best[2] / best[0], best[3] / best[0]);
    let (r, g, b) = from_hsl(h, s.min(0.8), l.clamp(0.62, 0.76));
    let byte = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u32;
    (byte(r) << 16) | (byte(g) << 8) | byte(b)
}

/// RGB in 0..1 to hue (0..1), saturation and lightness.
fn to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-9 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s.min(1.0), l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h * 6.0;
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    // Around the colour wheel in sixths, the strongest channel takes `c`,
    // the rising or falling one `x`, and the third stays at zero.
    let sextant = (hp as usize).min(5);
    let strong = [0, 1, 1, 2, 2, 0][sextant];
    let middle = [1, 0, 2, 1, 0, 2][sextant];
    let mut rgb = [0.0; 3];
    rgb[strong] = c;
    rgb[middle] = x;
    let [r, g, b] = rgb;
    let m = l - c / 2.0;
    (r + m, g + m, b + m)
}

fn hash(bytes: &[u8]) -> u64 {
    // FNV-1a: enough to notice that a cover changed.
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// Read the session's track; the cover only when the song changed.
fn read_track(session: &Session, previous: &Track) -> Track {
    let mut track = Track::default();
    if let Ok(props) = session.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
        track.title = props.Title().map(|s| s.to_string()).unwrap_or_default();
        track.artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
        track.album = props.AlbumTitle().map(|s| s.to_string()).unwrap_or_default();
        if track.same_song(previous) && previous.art.is_some() {
            track.art = previous.art.clone();
            track.art_id = previous.art_id;
        } else if let Some(bytes) = props.Thumbnail().ok().and_then(|t| read_all(&t)) {
            track.art_id = hash(&bytes);
            track.art = decode_square(&bytes, ART_PX).map(Arc::new);
        }
        track.tint = if track.art_id == previous.art_id && previous.art.is_some() { previous.tint } else { track.art.as_ref().map(|a| cover_tint(&a.2)) };
    }
    if let Ok(info) = session.GetPlaybackInfo() {
        track.playing = info.PlaybackStatus().is_ok_and(|s| s == Status::Playing);
        // Shuffle and repeat are for music apps: not browsers, and only
        // while the app says it plays music and offers them.
        let music = info.PlaybackType().and_then(|t| t.Value()).is_ok_and(|t| t == MediaPlaybackType::Music)
            && {
                let id = crate::modules::media_apps::source_of(session);
                let display = crate::modules::media_apps::app_display_name(&id);
                !matches!(source_kind(&id, display.as_deref(), &[]), SourceKind::Browser | SourceKind::Game)
            };
        if music {
            if let Ok(controls) = info.Controls() {
                if controls.IsShuffleEnabled().unwrap_or(false) {
                    track.shuffle = Some(info.IsShuffleActive().and_then(|v| v.Value()).unwrap_or(false));
                }
                if controls.IsRepeatEnabled().unwrap_or(false) {
                    track.repeat = Some(match info.AutoRepeatMode().and_then(|v| v.Value()) {
                        Ok(MediaPlaybackAutoRepeatMode::List) => Repeat::All,
                        Ok(MediaPlaybackAutoRepeatMode::Track) => Repeat::One,
                        _ => Repeat::Off,
                    });
                }
            }
        }
    }
    if let Ok(timeline) = session.GetTimelineProperties() {
        let secs = |ticks: windows::Foundation::TimeSpan| ticks.Duration as f64 / 1e7;
        let start = timeline.StartTime().map(secs).unwrap_or(0.0);
        track.length = (timeline.EndTime().map(secs).unwrap_or(0.0) - start).max(0.0);
        track.position = (timeline.Position().map(secs).unwrap_or(0.0) - start).max(0.0);
        // Windows stamps the position when the player last reported it.
        if let Ok(updated) = timeline.LastUpdatedTime() {
            let reported = crate::time::windows_ticks_to_unix(updated.UniversalTime);
            let age = crate::time::unix_now() - reported;
            if track.playing && (0.0..86_400.0).contains(&age) {
                track.position += age;
            }
        }
    }
    track.read_at = Some(Instant::now());
    track
}


fn worker(shared: Arc<Mutex<Shared>>, inbox: Receiver<Command>, notify: isize) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let wake = || unsafe {
        let _ = PostMessageW(HWND(notify as *mut _), crate::app::WM_APP_WAKE, WPARAM(0), LPARAM(0));
    };
    let sessions = Sessions::RequestAsync().and_then(|op| op.get()).ok();
    let mut picker = Picker::new();
    let mut pending: Option<Command> = None;
    loop {
        let blocked = shared.lock().map(|s| s.blocked.clone()).unwrap_or_default();
        let mut pick = sessions.as_ref().map(|m| picker.pick(m, &blocked)).unwrap_or_default();
        // The cover was clicked: flip to the next app now, not a poll later.
        if matches!(pending.take(), Some(Command::ShowNext)) {
            picker.show_next(&pick);
            if let Some(m) = sessions.as_ref() {
                pick = picker.pick(m, &blocked);
            }
        }
        let Pick { session, shown, apps, ids: all } = pick;
        let any_session = !all.is_empty();
        if let Ok(mut s) = shared.lock() {
            if s.apps != apps || s.shown != shown {
                s.apps = apps;
                s.shown = shown;
                wake();
            }
            if all.iter().any(|id| !s.seen.contains(id)) {
                for id in all {
                    if !s.seen.contains(&id) {
                        s.seen.push(id);
                    }
                }
                s.seen_new = true;
                wake();
            }
        }
        // Commands first, so a click feels immediate.
        let mut acted = false;
        for command in pending.take().into_iter().chain(inbox.try_iter()) {
            if matches!(command, Command::ShowNext) {
                // Left for the next turn, which re-picks first.
                pending = Some(command);
                break;
            }
            run(session.as_ref(), any_session, command);
            acted = true;
        }
        let previous = shared.lock().map(|s| s.track.clone()).unwrap_or_default();
        let track = session.as_ref().map(|s| read_track(s, &previous)).unwrap_or_default();
        let changed = track.title != previous.title || track.playing != previous.playing || track.art_id != previous.art_id;
        {
            let Ok(mut s) = shared.lock() else { return };
            s.track = track;
        }
        if changed || acted {
            wake();
        }
        // Poll faster after a click, to show its effect quickly.
        let pause = if acted { 150 } else { 700 };
        if pending.is_none() {
            if let Ok(command) = inbox.recv_timeout(Duration::from_millis(pause)) {
                if matches!(command, Command::ShowNext) {
                    pending = Some(command);
                } else {
                    run(session.as_ref(), any_session, command);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_runs_on_only_while_playing() {
        let mut track = Track { title: "x".into(), position: 10.0, length: 200.0, read_at: Some(Instant::now() - Duration::from_secs(3)), ..Default::default() };
        assert_eq!(track.position_now(), 10.0);
        track.playing = true;
        assert!(track.position_now() >= 12.9);
        track.position = 199.0;
        assert_eq!(track.position_now(), 200.0);
    }

    #[test]
    fn prefs_round_trip_through_text() {
        let prefs = Prefs {
            tab_always: true,
            seek_left: false,
            switch_on_start: true,
            adhan_pause: false,
            adhan_resume: false,
            sources: vec!["Spotify.exe".into(), "MSEdge".into()],
            blocked: vec!["MSEdge".into()],
        };
        assert_eq!(Prefs::from_text(&prefs.to_text()), prefs);
        assert_eq!(Prefs::from_text(""), Prefs::default());
        assert!(!prefs.allowed("MSEdge"));
        assert!(prefs.allowed("Spotify.exe"));
    }

    #[test]
    fn playback_pauses_for_the_adhan_and_resumes_after() {
        let prefs = Prefs::default();
        let mut paused = false;
        assert!(matches!(adhan_step(&prefs, true, true, &mut paused), Some(Command::Pause)));
        assert!(adhan_step(&prefs, false, true, &mut paused).is_none());
        assert!(matches!(adhan_step(&prefs, false, false, &mut paused), Some(Command::Play)));
        assert!(!paused);
        // Nothing was playing: nothing to resume.
        assert!(adhan_step(&prefs, false, true, &mut paused).is_none());
        assert!(adhan_step(&prefs, false, false, &mut paused).is_none());
        let keep_paused = Prefs { adhan_resume: false, ..Prefs::default() };
        assert!(adhan_step(&keep_paused, true, true, &mut paused).is_some());
        assert!(adhan_step(&keep_paused, false, false, &mut paused).is_none());
        let off = Prefs { adhan_pause: false, ..Prefs::default() };
        assert!(adhan_step(&off, true, true, &mut paused).is_none());
    }

    #[test]
    fn sources_get_readable_names() {
        assert_eq!(source_info("Spotify.exe").0, "Spotify");
        assert_eq!(source_info("MSEdge").0, "Microsoft Edge");
        assert_eq!(source_info("MSEdge").1, "Tabs playing video or audio");
        assert_eq!(source_info("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic").0, "Media Player");
        assert_eq!(source_info("308046B0AF4A39CB").0, "Firefox");
        assert_eq!(source_info_named("C:\\Apps\\strawberry.exe", None).0, "Strawberry");
        assert_eq!(source_info_named("Contoso.Player_abc123!App", None).0, "Player");
        assert_eq!(source_info_named("F0DC299D809B9700", Some("Zen")), ("Zen".into(), "Tabs playing video or audio", 0xFF7139));
        assert_eq!(source_info_named("F0DC299D809B9700", None).0, "Firefox-based browser");
        assert_eq!(source_info_named("Contoso.Player_abc123!App", Some("Contoso Player")).0, "Contoso Player");
    }

    /// A 4 x 4 premultiplied BGRA picture of one colour.
    fn solid(r: u8, g: u8, b: u8) -> Vec<u8> {
        [b, g, r, 255].repeat(16)
    }

    #[test]
    fn the_tint_follows_the_cover_and_reads_on_black() {
        let tint = cover_tint(&solid(0xE5, 0x6A, 0x1F));
        let (r, g, b) = ((tint >> 16) & 0xFF, (tint >> 8) & 0xFF, tint & 0xFF);
        assert!(r > g && g > b, "an orange cover gives an orange tint: {tint:06X}");
        let (_, _, l) = to_hsl(f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0);
        assert!((0.61..=0.77).contains(&l), "lifted to read on black: {l}");
        // A dark navy cover is lifted too.
        let navy = cover_tint(&solid(0x10, 0x1C, 0x4A));
        assert!(to_hsl(f64::from((navy >> 16) & 0xFF) / 255.0, f64::from((navy >> 8) & 0xFF) / 255.0, f64::from(navy & 0xFF) / 255.0).2 > 0.6);
    }

    #[test]
    fn grey_covers_get_the_neutral_tint() {
        assert_eq!(cover_tint(&solid(0x80, 0x80, 0x80)), NEUTRAL_TINT);
        assert_eq!(cover_tint(&solid(0, 0, 0)), NEUTRAL_TINT);
        assert_eq!(cover_tint(&[]), NEUTRAL_TINT);
    }

    #[test]
    fn artists_are_cut_at_whole_names() {
        assert_eq!(artists_line("Sami Ellis", 36), "Sami Ellis");
        assert_eq!(artists_line("A, B & C", 36), "A, B & C");
        let many = "Sami Ellis, Noor Haddad, Idris Lane, Maya Okoro, Theo Grant";
        let cut = artists_line(many, 36);
        assert_eq!(cut, "Sami Ellis, Noor Haddad, Idris Lane\u{2026}");
        assert!(cut.chars().count() <= 37);
        let long = "x".repeat(60);
        assert_eq!(artists_line(&long, 36).chars().count(), 36);
    }

    #[test]
    fn repeat_steps_off_all_one_off() {
        assert_eq!(Repeat::Off.next(), Repeat::All);
        assert_eq!(Repeat::All.next(), Repeat::One);
        assert_eq!(Repeat::One.next(), Repeat::Off);
    }

    #[test]
    fn clock_formats_minutes_and_seconds() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(125.4), "2:05");
    }
}
