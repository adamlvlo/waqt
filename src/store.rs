//! Waqt's saved state: small `key=value` text files in the data folder
//! (%APPDATA%\Waqt, or WAQT_DATA_DIR for isolated runs). Every file has
//! one owner, and every write replaces the whole file atomically, so a
//! crash mid-write leaves the previous copy intact.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The data folder, created on first use.
pub fn dir() -> PathBuf {
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let override_dir = std::env::var(crate::identity::DATA_OVERRIDE_ENV).ok();
    let folder = crate::identity::data_dir(&roaming, override_dir.as_deref());
    let _ = fs::create_dir_all(&folder);
    folder
}

/// A file's text, or "" when it is missing or unreadable.
pub fn read(name: &str) -> String {
    read_checked(name).unwrap_or_default()
}

pub fn read_checked(name: &str) -> io::Result<String> {
    fs::read_to_string(dir().join(name))
}

/// Replace a file, ignoring failure (for state that is cheap to lose).
pub fn write(name: &str, text: &str) {
    let _ = write_checked(name, text);
}

/// Replace a file and report whether it worked.
pub fn write_checked(name: &str, text: &str) -> io::Result<()> {
    write_path_checked(&dir().join(name), text)
}

/// Write `text` beside `path` first, then swap it into place in one step.
pub fn write_path_checked(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let staged = path.with_extension("tmp");
    fs::write(&staged, text)?;
    swap_into_place(&staged, path).inspect_err(|_| {
        let _ = fs::remove_file(&staged);
    })
}

#[cfg(windows)]
fn swap_into_place(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (from, to) = (wide(from), wide(to));
    unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) }
        .map_err(io::Error::other)
}

#[cfg(not(windows))]
fn swap_into_place(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

/// Read `key=value` lines. Blank lines, `#` comments and lines without
/// `=` are skipped; a key given twice keeps its last value.
pub fn parse_kv(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            map.insert(key.trim().to_owned(), value.trim().to_owned());
        }
    }
    map
}

pub fn write_kv(map: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    for (key, value) in map {
        out.push_str(key);
        out.push('=');
        out.push_str(value);
        out.push('\n');
    }
    out
}

fn flag(map: &BTreeMap<String, String>, key: &str, default: bool) -> bool {
    match map.get(key).map(String::as_str) {
        Some("1" | "true" | "on") => true,
        Some("0" | "false" | "off") => false,
        _ => default,
    }
}

fn bit(on: bool) -> String {
    if on { "1" } else { "0" }.to_owned()
}

/// A setting with a fixed set of values. Each value is written to the
/// settings file as `key` and shown in the settings window as `label`;
/// `ALL` lists the values in the order they are offered.
macro_rules! choice {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident = ($key:literal, $label:literal), )+
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )+
        }

        impl $name {
            pub const ALL: [$name; [$($key),+].len()] = [$($name::$variant),+];

            pub fn key(self) -> &'static str {
                match self { $($name::$variant => $key,)+ }
            }

            pub fn label(self) -> &'static str {
                match self { $($name::$variant => $label,)+ }
            }

            fn lookup(key: &str) -> Option<$name> {
                $name::ALL.into_iter().find(|value| value.key() == key)
            }
        }
    };
}

choice! {
    /// The resting look of the closed notch.
    pub enum NotchStyle {
        /// A wide connected notch (used for the open panel; not offered).
        Full = ("full", "Full notch"),
        /// A small rounded point with the prayer countdown ring.
        Minimal = ("minimal", "Triangle"),
        /// A capsule floating just off the edge.
        Pill = ("pill", "Floating pill"),
        /// Nothing at rest.
        Hidden = ("hidden", "Hidden until active"),
    }
}

impl NotchStyle {
    /// What the settings window lets people pick.
    pub const CHOICES: [NotchStyle; 2] = [NotchStyle::Minimal, NotchStyle::Pill];

    pub fn index(self) -> usize {
        NotchStyle::ALL.iter().position(|s| *s == self).unwrap_or(1)
    }

    /// The pickable style a stored value stands for.
    pub fn offered(self) -> NotchStyle {
        if self == NotchStyle::Pill {
            NotchStyle::Pill
        } else {
            NotchStyle::Minimal
        }
    }

    /// Reads a stored style; "compact" is the Triangle's old name.
    pub fn from_key(key: &str) -> Option<NotchStyle> {
        if key == "compact" { Some(NotchStyle::Minimal) } else { NotchStyle::lookup(key) }
    }

    /// Seconds the pointer rests on the closed notch before it opens. The
    /// smaller the shape, the longer it waits, so reaching past it for a
    /// browser tab does not open it by accident.
    pub fn hover_delay(self) -> f64 {
        match self {
            NotchStyle::Full => 0.0,
            NotchStyle::Minimal => 0.15,
            NotchStyle::Pill => 0.3,
            NotchStyle::Hidden => 0.35,
        }
    }
}

choice! {
    /// The module the Pill shows to the right of the time. The prayer ring
    /// on the left always stays. The label doubles as the module's title.
    pub enum PillModule {
        Off = ("off", "Off"),
        Media = ("media", "Media"),
        Water = ("water", "Water"),
        Performance = ("performance", "Performance"),
    }
}

impl PillModule {
    /// The module's title, or None for Off.
    pub fn title(self) -> Option<&'static str> {
        (self != PillModule::Off).then(|| self.label())
    }

    pub fn from_key(key: &str) -> Option<PillModule> {
        PillModule::lookup(key)
    }
}

choice! {
    /// Which reading the Pill's Performance line follows.
    pub enum PillReading {
        Processor = ("processor", "Processor"),
        Memory = ("memory", "Memory"),
    }
}

impl PillReading {
    pub fn from_key(key: &str) -> Option<PillReading> {
        PillReading::lookup(key)
    }
}

choice! {
    /// The short sound for early reminders and water nudges.
    pub enum Sound {
        Off = ("off", "Off"),
        Chime = ("chime", "Chime"),
        Bell = ("bell", "Bell"),
        Pop = ("pop", "Pop"),
        Marimba = ("marimba", "Marimba"),
        Windows = ("windows", "Windows"),
    }
}

impl Sound {
    pub fn from_key(key: &str) -> Option<Sound> {
        Sound::lookup(key)
    }
}

choice! {
    /// A side of the screen. The notch rests on the first two.
    pub enum Edge {
        Top = ("top", "Top"),
        Bottom = ("bottom", "Bottom"),
        Left = ("left", "Left"),
        Right = ("right", "Right"),
    }
}

impl Edge {
    /// The edges the notch can rest on.
    pub const NOTCH: [Edge; 2] = [Edge::Top, Edge::Bottom];

    pub fn from_key(key: &str) -> Option<Edge> {
        Edge::lookup(key)
    }

    /// True for the left and right sides of the screen.
    pub fn vertical(self) -> bool {
        !Edge::NOTCH.contains(&self)
    }
}

/// App-wide preferences (settings.txt). Prayer, water and notification
/// preferences live in their own files.
#[derive(Clone, Debug)]
pub struct Settings {
    // Where the notch sits and how it looks.
    pub style: NotchStyle,
    /// Any point on the monitor picked in Settings; None means the primary.
    pub monitor: Option<(i32, i32)>,
    /// The side picked in Settings. When Windows reports where the taskbar
    /// is, that wins.
    pub edge: Edge,
    /// How far along that side the notch sits, as a 0..1 share of the
    /// work area.
    pub pos: f32,
    /// False hides the closed notch until something needs showing.
    pub notch_enabled: bool,

    pub sound: Sound,
    /// Panels switched off in Settings > Modules (by title).
    pub hidden_panels: Vec<String>,
    /// Title of the panel picked last; the notch reopens on it.
    pub last_tab: String,
    /// The tab bar's order, by title, as arranged in Settings > Modules.
    /// Panels not listed follow in their usual order.
    pub tab_order: Vec<String>,
    /// Open the notch on Prayer Times every time, instead of on the panel
    /// picked last.
    pub open_on_prayer: bool,
    pub clock12: bool,
    /// Slim down to a click-through sliver over maximised windows.
    pub make_room: bool,
    /// What the Pill shows beside the time.
    pub pill_module: PillModule,
    /// What the Pill's Performance line follows.
    pub pill_reading: PillReading,
    /// Ask GitHub for a newer release on start and twice a day.
    pub update_check: bool,
    /// Keys this build does not know, kept so nothing is lost on save.
    pub extra: BTreeMap<String, String>,
}

impl Settings {
    pub fn load() -> Settings {
        Settings::from_text(&read("settings.txt"))
    }

    pub fn from_text(text: &str) -> Settings {
        let map = parse_kv(text);
        let style = map.get("style").and_then(|s| NotchStyle::from_key(s)).unwrap_or(NotchStyle::Pill);
        let notch_enabled = if map.contains_key("notch_visibility_version") {
            flag(&map, "notch_enabled", true)
        } else {
            style != NotchStyle::Hidden
        };
        let monitor = map.get("monitor").and_then(|v| {
            let (x, y) = v.split_once(',')?;
            Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
        });
        let hidden_panels = map
            .get("hidden_panels")
            .map(|v| v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default();
        Settings {
            notch_enabled,
            style: style.offered(),
            edge: map.get("edge").and_then(|e| Edge::from_key(e)).unwrap_or(Edge::Top),
            pos: map.get("pos").and_then(|p| p.parse::<f32>().ok()).unwrap_or(0.5).clamp(0.0, 1.0),
            monitor,
            sound: map.get("sound").and_then(|s| Sound::from_key(s)).unwrap_or(Sound::Chime),
            hidden_panels,
            last_tab: map.get("last_tab").cloned().unwrap_or_default(),
            tab_order: map
                .get("tab_order")
                .map(|v| v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect())
                .unwrap_or_default(),
            open_on_prayer: map.get("open_on").is_some_and(|v| v == "prayer"),
            clock12: flag(&map, "clock12", true),
            make_room: flag(&map, "make_room", true),
            // Media was the only choice before there was a setting.
            pill_module: map.get("pill_module").and_then(|m| PillModule::from_key(m)).unwrap_or(PillModule::Media),
            pill_reading: map.get("pill_reading").and_then(|r| PillReading::from_key(r)).unwrap_or(PillReading::Processor),
            update_check: flag(&map, "update_check", true),
            extra: map,
        }
    }

    pub fn panel_hidden(&self, title: &str) -> bool {
        self.hidden_panels.iter().any(|t| t == title)
    }

    pub fn encoded(&self) -> String {
        let mut map = self.extra.clone();
        let mut put = |key: &str, value: String| {
            map.insert(key.to_owned(), value);
        };
        put("notch_enabled", bit(self.notch_enabled));
        put("notch_visibility_version", "1".into());
        put("style", self.style.key().into());
        put("edge", self.edge.key().into());
        put("pos", format!("{:.4}", self.pos));
        put("sound", self.sound.key().into());
        put("hidden_panels", self.hidden_panels.join(","));
        put("open_on", if self.open_on_prayer { "prayer" } else { "last" }.into());
        put("clock12", bit(self.clock12));
        put("make_room", bit(self.make_room));
        put("pill_module", self.pill_module.key().into());
        put("pill_reading", self.pill_reading.key().into());
        put("update_check", bit(self.update_check));
        if !self.last_tab.is_empty() {
            put("last_tab", self.last_tab.clone());
        }
        if !self.tab_order.is_empty() {
            put("tab_order", self.tab_order.join(","));
        }
        match self.monitor {
            Some((x, y)) => {
                map.insert("monitor".into(), format!("{x},{y}"));
            }
            None => {
                map.remove("monitor");
            }
        }
        write_kv(&map)
    }

    pub fn save(&self) {
        write("settings.txt", &self.encoded());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kv_parsing_skips_noise_and_keeps_the_last_value() {
        let map = parse_kv("# note\n\n a = 1 \nno-equals\na=2\nb=x=y\n");
        assert_eq!(map.get("a").map(String::as_str), Some("2"));
        assert_eq!(map.get("b").map(String::as_str), Some("x=y"));
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let mut s = Settings::from_text("");
        s.style = NotchStyle::Pill;
        s.edge = Edge::Bottom;
        s.pos = 0.25;
        s.monitor = Some((-1920, 540));
        s.hidden_panels = vec!["Water Reminder".into()];
        s.clock12 = false;
        s.open_on_prayer = true;
        let back = Settings::from_text(&s.encoded());
        assert_eq!(back.style, NotchStyle::Pill);
        assert_eq!(back.edge, Edge::Bottom);
        assert!((back.pos - 0.25).abs() < 1e-4);
        assert_eq!(back.monitor, Some((-1920, 540)));
        assert!(back.panel_hidden("Water Reminder"));
        assert!(!back.clock12);
        assert!(back.open_on_prayer);
        assert!(!Settings::from_text("").open_on_prayer);
        assert!(Settings::from_text("").tab_order.is_empty());
        let mut s = Settings::from_text("");
        s.tab_order = vec!["Media".into(), "Prayer Times".into(), "Water".into()];
        assert_eq!(Settings::from_text(&s.encoded()).tab_order, s.tab_order);
    }

    #[test]
    fn the_pill_module_round_trips_and_defaults_to_media() {
        assert_eq!(Settings::from_text("").pill_module, PillModule::Media);
        assert_eq!(Settings::from_text("pill_module=nonsense").pill_module, PillModule::Media);
        for choice in PillModule::ALL {
            let mut s = Settings::from_text("");
            s.pill_module = choice;
            assert_eq!(Settings::from_text(&s.encoded()).pill_module, choice);
        }
        assert_eq!(Settings::from_text("").pill_reading, PillReading::Processor);
        let mut s = Settings::from_text("");
        s.pill_reading = PillReading::Memory;
        assert_eq!(Settings::from_text(&s.encoded()).pill_reading, PillReading::Memory);
    }

    #[test]
    fn unknown_keys_are_kept_on_save() {
        let s = Settings::from_text("someday=1\n");
        assert!(s.encoded().contains("someday=1"));
    }

    #[test]
    fn only_the_two_offered_styles_load() {
        assert_eq!(Settings::from_text("style=full").style, NotchStyle::Minimal);
        assert_eq!(Settings::from_text("style=compact").style, NotchStyle::Minimal);
        assert_eq!(Settings::from_text("style=pill").style, NotchStyle::Pill);
    }

    #[test]
    fn an_explicit_off_choice_for_the_resting_notch_is_kept() {
        assert!(!Settings::from_text("notch_enabled=0\nnotch_visibility_version=1").notch_enabled);
        assert!(Settings::from_text("style=minimal").notch_enabled);
        assert!(!Settings::from_text("style=hidden").notch_enabled);
    }

    #[test]
    fn atomic_writes_replace_the_whole_file() {
        let folder = std::env::temp_dir().join(format!("waqt-store-test-{}", std::process::id()));
        let file = folder.join("a.txt");
        write_path_checked(&file, "first").unwrap();
        write_path_checked(&file, "second").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "second");
        assert!(!file.with_extension("tmp").exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
