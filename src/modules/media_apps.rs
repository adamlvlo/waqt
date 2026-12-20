//! Which apps the Media panel can flip between, and which one it shows.
//!
//! Clicking the cover in the open notch moves on to the next app that is
//! playing. Browsers and music or video players count; games do not, even
//! when they hand Windows a media session for their soundtrack.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Sessions,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::MediaPlaybackType;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY};

/// What kind of app a media source is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Browser,
    Player,
    Game,
    /// An app Waqt does not know: it counts only when it says it plays
    /// music or video.
    Other,
}

const BROWSERS: &[&str] = &["msedge", "chrome", "308046b0af4a39cb", "firefox", "brave", "opera", "vivaldi", "librewolf", "waterfox"];

/// Browsers recognised by the name Windows shows for them (Start menu),
/// for those whose session ID says nothing (Firefox's forks).
pub const BROWSER_NAMES: &[&str] = &["zen", "firefox", "librewolf", "waterfox", "floorp", "mullvad browser", "tor browser", "mercury", "chromium", "thorium", "arc"];

const PLAYERS: &[&str] = &[
    "spotify", "zunemusic", "zunevideo", "applemusic", "itunes", "tidal", "deezer", "amazonmusic", "vlc", "foobar2000", "musicbee", "aimp",
    "youtube", "winamp", "mpc-hc", "mpc-be", "potplayer", "mpv", "plex", "jellyfin", "netflix", "disney", "primevideo", "soundcloud",
    "audacious", "strawberry", "clementine", "dopamine", "pandora", "qobuz", "kodi",
];

/// Folders and launchers that games live under.
const GAME_MARKERS: &[&str] = &[
    "steamapps", "epic games", "xboxgames", "gog games", "gog galaxy\\games", "riot games", "ea games", "ubisoft game launcher\\games",
    "battle.net\\", "rockstar games", "minecraft", "roblox", "game.exe", "-win64-shipping", "unityplayer",
];

/// The kind of a source, from its AppUserModelID and the name Windows
/// shows for it (`app_display_name`). `games` holds the exe names Windows'
/// Game Bar has recognised as games (lowercase).
pub fn source_kind(aumid: &str, display: Option<&str>, games: &[String]) -> SourceKind {
    let id = aumid.to_ascii_lowercase();
    if GAME_MARKERS.iter().any(|m| id.contains(m)) || games.iter().any(|g| exe_name(&id) == g.as_str()) {
        return SourceKind::Game;
    }
    if BROWSERS.iter().any(|b| id.contains(b)) || is_firefox_family_id(aumid) || display.is_some_and(is_browser_name) {
        return SourceKind::Browser;
    }
    if PLAYERS.iter().any(|p| id.contains(p)) || display.is_some_and(|d| PLAYERS.iter().any(|p| d.to_ascii_lowercase().contains(p))) {
        return SourceKind::Player;
    }
    SourceKind::Other
}

/// Firefox and its forks (Zen, LibreWolf, Waterfox, Floorp...) give their
/// media sessions a 16-digit hex hash of their install folder as the ID.
pub fn is_firefox_family_id(aumid: &str) -> bool {
    aumid.len() == 16 && aumid.chars().all(|c| c.is_ascii_hexdigit())
}

/// A display name that is a browser's ("Zen", "LibreWolf"...). Matches
/// whole words, so "Arcade" is not Arc.
pub fn is_browser_name(display: &str) -> bool {
    let name = display.to_ascii_lowercase();
    BROWSER_NAMES.iter().any(|b| {
        name.match_indices(b).any(|(at, _)| {
            let before = name[..at].chars().next_back();
            let after = name[at + b.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    })
}

/// The name Windows shows for an AppUserModelID (as in the Start menu),
/// looked up once per ID. None when Windows has no app by that ID.
pub fn app_display_name(aumid: &str) -> Option<String> {
    static NAMES: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    if aumid.is_empty() {
        return None;
    }
    let names = NAMES.get_or_init(Default::default);
    if let Some(known) = names.lock().ok()?.get(aumid) {
        return known.clone();
    }
    let found = shell_display_name(aumid);
    if let Ok(mut names) = names.lock() {
        names.insert(aumid.to_owned(), found.clone());
    }
    found
}

/// Ask the shell's Applications folder (shell:AppsFolder) for the app.
fn shell_display_name(aumid: &str) -> Option<String> {
    unsafe {
        let path = HSTRING::from(format!("shell:AppsFolder\\{aumid}"));
        let item: IShellItem = SHCreateItemFromParsingName(&path, None).ok()?;
        let raw = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let name = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case(aumid))
    }
}

/// The file name at the end of a path or AppUserModelID ("x.exe").
fn exe_name(id: &str) -> &str {
    id.rsplit(['\\', '/']).next().unwrap_or(id)
}

/// Exe names (lowercase) under HKCU\System\GameConfigStore\Children,
/// where Windows lists the games it has seen on this PC.
fn games_from_registry() -> Vec<String> {
    const KEY: PCWSTR = w!("System\\GameConfigStore\\Children");
    let mut games = Vec::new();
    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_READ, &mut root).is_err() {
            return games;
        }
        for index in 0..4096 {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(root, index, PWSTR(name.as_mut_ptr()), &mut len, None, PWSTR::null(), None, None).is_err() {
                break;
            }
            let mut path = [0u16; 1024];
            let mut bytes = (path.len() * 2) as u32;
            let read = RegGetValueW(root, PCWSTR(name.as_ptr()), w!("MatchedExeFullPath"), RRF_RT_REG_SZ, None, Some(path.as_mut_ptr().cast()), Some(&mut bytes));
            if read.is_err() {
                continue;
            }
            let chars = (bytes as usize / 2).min(path.len());
            let full = String::from_utf16_lossy(&path[..chars]).trim_end_matches('\0').to_ascii_lowercase();
            let exe = exe_name(&full).to_owned();
            if !exe.is_empty() && !games.contains(&exe) {
                games.push(exe);
            }
        }
        let _ = RegCloseKey(root);
    }
    games
}

/// One app with a media session, as the picker weighs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub playing: bool,
    /// Allowed in Settings, and a browser or player rather than a game.
    pub switchable: bool,
    pub allowed: bool,
    pub game: bool,
}

/// The app the user flipped to, and Windows' current app at that moment.
/// It holds until Windows moves on to another app (something new started)
/// or the app's session goes away.
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub id: String,
    pub current: String,
}

/// Which entry to show: the pinned app, else Windows' current one, else one
/// that is playing, else any allowed one. Games come last.
pub fn choose(entries: &[Entry], current: Option<&str>, pin: &mut Option<Pin>) -> Option<usize> {
    if let Some(p) = pin.as_ref() {
        let still = current.unwrap_or("") == p.current;
        match entries.iter().position(|e| e.id == p.id && e.allowed) {
            Some(i) if still => return Some(i),
            _ => *pin = None,
        }
    }
    let usable = |e: &Entry| e.allowed && !e.game;
    if let Some(i) = current.and_then(|c| entries.iter().position(|e| e.id == c && usable(e))) {
        return Some(i);
    }
    entries
        .iter()
        .position(|e| usable(e) && e.playing)
        .or_else(|| entries.iter().position(usable))
        .or_else(|| current.and_then(|c| entries.iter().position(|e| e.id == c && e.allowed)))
        .or_else(|| entries.iter().position(|e| e.allowed))
}

/// The apps the dots stand for: those playing that can be switched to, plus
/// the one shown even if paused, in session order.
pub fn switch_list(entries: &[Entry], shown: Option<usize>) -> Vec<String> {
    entries.iter().enumerate().filter(|(i, e)| e.switchable && (e.playing || Some(*i) == shown)).map(|(_, e)| e.id.clone()).collect()
}

/// The app after `shown` in `apps`, wrapping round.
pub fn next_app(apps: &[String], shown: &str) -> Option<String> {
    if apps.len() < 2 {
        return None;
    }
    let at = apps.iter().position(|a| a == shown).map_or(0, |i| i + 1);
    Some(apps[at % apps.len()].clone())
}

/// What the worker shows now.
#[derive(Default)]
pub struct Pick {
    pub session: Option<Session>,
    /// The source shown.
    pub shown: String,
    /// What the dots stand for (see `switch_list`).
    pub apps: Vec<String>,
    /// Every source app with a session now.
    pub ids: Vec<String>,
}

/// Lives on the media worker thread.
pub struct Picker {
    pin: Option<Pin>,
    current: String,
    games: Vec<String>,
    games_read: Option<Instant>,
}

const GAMES_REFRESH: Duration = Duration::from_secs(5 * 60);

impl Picker {
    pub fn new() -> Picker {
        Picker { pin: None, current: String::new(), games: Vec::new(), games_read: None }
    }

    pub fn pick(&mut self, manager: &Sessions, blocked: &[String]) -> Pick {
        if self.games_read.is_none_or(|at| at.elapsed() > GAMES_REFRESH) {
            self.games = games_from_registry();
            self.games_read = Some(Instant::now());
        }
        let all: Vec<Session> = manager.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default();
        // One entry per app, keeping the session that plays if it has several.
        let mut entries: Vec<Entry> = Vec::new();
        let mut sessions: Vec<Session> = Vec::new();
        for session in all {
            let id = source_of(&session);
            if id.is_empty() {
                continue;
            }
            let playing = session.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|st| st == Status::Playing);
            if let Some(i) = entries.iter().position(|e| e.id == id) {
                if playing && !entries[i].playing {
                    entries[i].playing = true;
                    sessions[i] = session;
                }
                continue;
            }
            let allowed = !blocked.contains(&id);
            let kind = source_kind(&id, app_display_name(&id).as_deref(), &self.games);
            let switchable = allowed
                && match kind {
                    SourceKind::Browser | SourceKind::Player => true,
                    SourceKind::Game => false,
                    SourceKind::Other => plays_music_or_video(&session),
                };
            entries.push(Entry { id, playing, switchable, allowed, game: kind == SourceKind::Game });
            sessions.push(session);
        }
        self.current = manager.GetCurrentSession().ok().map(|s| source_of(&s)).unwrap_or_default();
        let current = (!self.current.is_empty()).then_some(self.current.as_str());
        let shown = choose(&entries, current, &mut self.pin);
        Pick {
            session: shown.map(|i| sessions[i].clone()),
            shown: shown.map(|i| entries[i].id.clone()).unwrap_or_default(),
            apps: switch_list(&entries, shown),
            ids: entries.into_iter().map(|e| e.id).collect(),
        }
    }

    /// Flip to the app after the one shown.
    pub fn show_next(&mut self, last: &Pick) {
        if let Some(id) = next_app(&last.apps, &last.shown) {
            self.pin = Some(Pin { id, current: self.current.clone() });
        }
    }
}

pub fn source_of(session: &Session) -> String {
    session.SourceAppUserModelId().map(|s| s.to_string()).unwrap_or_default()
}

fn plays_music_or_video(session: &Session) -> bool {
    let Ok(props) = session.TryGetMediaPropertiesAsync().and_then(|op| op.get()) else { return false };
    props.PlaybackType().and_then(|t| t.Value()).is_ok_and(|t| t == MediaPlaybackType::Music || t == MediaPlaybackType::Video)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, playing: bool) -> Entry {
        Entry { id: id.into(), playing, switchable: true, allowed: true, game: false }
    }

    #[test]
    fn browsers_and_players_count_but_games_do_not() {
        let none: Vec<String> = Vec::new();
        assert_eq!(source_kind("MSEdge", None, &none), SourceKind::Browser);
        assert_eq!(source_kind("Chrome", None, &none), SourceKind::Browser);
        assert_eq!(source_kind("308046B0AF4A39CB", None, &none), SourceKind::Browser);
        assert_eq!(source_kind("Spotify.exe", None, &none), SourceKind::Player);
        assert_eq!(source_kind("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic", None, &none), SourceKind::Player);
        assert_eq!(source_kind("C:\\Program Files (x86)\\Steam\\steamapps\\common\\Hades\\x64\\Hades.exe", None, &none), SourceKind::Game);
        assert_eq!(source_kind("Microsoft.MinecraftUWP_8wekyb3d8bbwe!App", None, &none), SourceKind::Game);
        assert_eq!(source_kind("Contoso.Player_abc123!App", None, &none), SourceKind::Other);
        let games = vec!["eldenring.exe".to_owned()];
        assert_eq!(source_kind("D:\\Games\\ELDEN RING\\eldenring.exe", None, &games), SourceKind::Game);
        assert_eq!(source_kind("eldenring.exe", None, &games), SourceKind::Game);
    }

    #[test]
    fn firefox_forks_are_browsers() {
        let none: Vec<String> = Vec::new();
        // Zen's ID on one PC: a hash of its install folder.
        assert!(is_firefox_family_id("F0DC299D809B9700"));
        assert!(!is_firefox_family_id("Spotify.exe"));
        assert_eq!(source_kind("F0DC299D809B9700", None, &none), SourceKind::Browser);
        assert_eq!(source_kind("Contoso.Zen_abc!App", Some("Zen"), &none), SourceKind::Browser);
        assert_eq!(source_kind("x.exe", Some("LibreWolf"), &none), SourceKind::Browser);
        assert_eq!(source_kind("x.exe", Some("Arcade Racer"), &none), SourceKind::Other);
        assert_eq!(source_kind("x.exe", Some("Citizen"), &none), SourceKind::Other);
        assert_eq!(source_kind("x.exe", Some("VLC media player"), &none), SourceKind::Player);
    }

    #[test]
    fn the_next_app_wraps_round() {
        let apps: Vec<String> = vec!["a".into(), "b".into(), "c".into()];
        assert_eq!(next_app(&apps, "a").as_deref(), Some("b"));
        assert_eq!(next_app(&apps, "c").as_deref(), Some("a"));
        assert_eq!(next_app(&apps, "gone").as_deref(), Some("a"));
        assert_eq!(next_app(&apps[..1], "a"), None);
    }

    #[test]
    fn dots_stand_for_playing_apps_and_the_one_shown() {
        let mut game = entry("game", true);
        game.switchable = false;
        game.game = true;
        let entries = vec![entry("spotify", false), entry("edge", true), game, entry("chrome", true)];
        assert_eq!(switch_list(&entries, Some(0)), vec!["spotify", "edge", "chrome"]);
        assert_eq!(switch_list(&entries, Some(1)), vec!["edge", "chrome"]);
    }

    #[test]
    fn a_pin_holds_until_windows_moves_on() {
        let entries = vec![entry("spotify", true), entry("edge", true)];
        let mut pin = Some(Pin { id: "edge".into(), current: "spotify".into() });
        assert_eq!(choose(&entries, Some("spotify"), &mut pin), Some(1));
        assert!(pin.is_some());
        // Something new started in Spotify: Windows' current app changed.
        assert_eq!(choose(&entries, Some("edge"), &mut pin), Some(1));
        assert!(pin.is_none());
        // The pinned app went away.
        let mut pin = Some(Pin { id: "chrome".into(), current: "spotify".into() });
        assert_eq!(choose(&entries, Some("spotify"), &mut pin), Some(0));
        assert!(pin.is_none());
    }

    #[test]
    fn games_are_shown_only_when_nothing_else_is_there() {
        let mut game = entry("game", true);
        game.game = true;
        game.switchable = false;
        let entries = vec![game.clone(), entry("edge", false)];
        assert_eq!(choose(&entries, Some("game"), &mut None), Some(1));
        assert_eq!(choose(&[game], Some("game"), &mut None), Some(0));
    }
}
