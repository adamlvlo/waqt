//! Everything Waqt plays.
//!
//! * The adhan: the bundled recording, unpacked once to local app data and
//!   played through MCI (which decodes MP3 on every Windows edition with
//!   media playback).
//! * Short cues for early reminders and water nudges: synthesised here into
//!   small in-memory WAV files the first time each is needed, or the user's
//!   own Windows notification sound.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::Win32::Media::Multimedia::mciSendStringW;

use crate::notification::{AlertPhase, Presentation};
use crate::store::Sound;

static ADHAN_MP3: &[u8] = include_bytes!("../assets/sounds/adhan.mp3");
/// Name of the unpacked copy; change it whenever the recording changes.
const ADHAN_FILE: &str = "adhan-azeez-v1.mp3";
const ADHAN_ALIAS: &str = "waqt_adhan";

/// The cue `chime()` plays, as an index into `Sound::ALL`.
static CUE: AtomicU8 = AtomicU8::new(1);
/// Self-tests silence everything (they run on the user's own PC).
static SILENT: AtomicBool = AtomicBool::new(false);
/// The adhan device is open (playing, or finished but not yet released).
static ADHAN_OPEN: AtomicBool = AtomicBool::new(false);

/// The playing adhan: when it started, its volume, and when it was asked
/// to finish (acknowledged), if it has been.
struct AdhanRun {
    started: Instant,
    volume: u8,
    finish: Option<Instant>,
}
static ADHAN_RUN: Mutex<Option<AdhanRun>> = Mutex::new(None);

const SAMPLE_RATE: u32 = 44_100;

pub fn set(cue: Sound) {
    let index = Sound::ALL.iter().position(|s| *s == cue).unwrap_or(1);
    CUE.store(index as u8, Ordering::Relaxed);
}

pub fn mute(on: bool) {
    SILENT.store(on, Ordering::Relaxed);
}

fn silent() -> bool {
    SILENT.load(Ordering::Relaxed)
}

/// Play the chosen cue. False when it is switched off (or muted).
pub fn chime() -> bool {
    play(Sound::ALL[usize::from(CUE.load(Ordering::Relaxed)) % Sound::ALL.len()])
}

/// The water nudge's own sound, so it is never mistaken for a prayer
/// reminder: a soft droplet. Quiet when the chosen cue is Off.
pub fn water() -> bool {
    let chosen = Sound::ALL[usize::from(CUE.load(Ordering::Relaxed)) % Sound::ALL.len()];
    if silent() || chosen == Sound::Off {
        return false;
    }
    static WAV: OnceLock<Vec<u8>> = OnceLock::new();
    let bytes = WAV.get_or_init(|| pcm16_wav(&render_droplet()));
    unsafe {
        let _ = PlaySoundW(PCWSTR(bytes.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
    true
}

/// Two water droplets: each a pure tone whose pitch rises quickly as it
/// fades (the "bloop" of a drop), the second smaller and higher.
fn render_droplet() -> Vec<f32> {
    let rate = SAMPLE_RATE as f32;
    let mut out = vec![0.0f32; (0.6 * rate) as usize];
    for (at, from, to, level) in [(0.0f32, 420.0f32, 980.0f32, 0.42f32), (0.16, 620.0, 1320.0, 0.30)] {
        let first = (at * rate) as usize;
        let mut phase = 0.0f32;
        for (i, sample) in out.iter_mut().enumerate().skip(first) {
            let t = (i - first) as f32 / rate;
            // The pitch glides up over about 60 ms, then holds.
            let glide = 1.0 - (-t / 0.02).exp();
            let hz = from + (to - from) * glide;
            phase += std::f32::consts::TAU * hz / rate;
            let attack = (t * 800.0).min(1.0);
            *sample += phase.sin() * attack * (-t * 18.0).exp() * level;
        }
    }
    out
}

/// Play one cue now (Settings plays a cue when it is picked).
pub fn play(cue: Sound) -> bool {
    if silent() || cue == Sound::Off {
        return false;
    }
    unsafe {
        if cue == Sound::Windows {
            let _ = PlaySoundW(w!("Notification.Default"), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
            return true;
        }
        match wav(cue) {
            Some(bytes) => {
                let _ = PlaySoundW(PCWSTR(bytes.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
                true
            }
            None => false,
        }
    }
}

/// The sound for a prayer reminder: the adhan when the time arrives (if
/// wanted, falling back to the cue), the cue for early reminders, nothing
/// for late catch-ups and previews.
pub fn prayer_alert(p: &Presentation) -> bool {
    if p.preview || !p.play_sound {
        return false;
    }
    // Follow-ups on an unanswered reminder chime, whatever their phase.
    if p.follow_up > 0 {
        return chime();
    }
    match p.phase {
        AlertPhase::OnTime if p.adhan => adhan(p.adhan_volume) || chime(),
        AlertPhase::OnTime | AlertPhase::Upcoming { .. } | AlertPhase::EndsSoon { .. } => chime(),
        AlertPhase::Late { .. } => false,
    }
}

// ------------------------------------------------------------------ adhan

fn mci(command: &str) -> Option<String> {
    let mut reply = [0u16; 128];
    let code = unsafe { mciSendStringW(&HSTRING::from(command), Some(&mut reply), HWND::default()) };
    if code != 0 {
        return None;
    }
    let len = reply.iter().position(|c| *c == 0).unwrap_or(reply.len());
    Some(String::from_utf16_lossy(&reply[..len]))
}

/// Local (not roaming) app data, so the recording never syncs.
fn adhan_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Waqt").join("sounds").join(ADHAN_FILE)
}

/// The unpacked recording, written (again) if missing or the wrong size.
fn unpacked_adhan() -> Option<PathBuf> {
    let path = adhan_path();
    let intact = std::fs::metadata(&path).is_ok_and(|m| m.len() == ADHAN_MP3.len() as u64);
    if !intact {
        std::fs::create_dir_all(path.parent()?).ok()?;
        let staged = path.with_extension("part");
        std::fs::write(&staged, ADHAN_MP3).ok()?;
        let _ = std::fs::remove_file(&path);
        std::fs::rename(&staged, &path).ok()?;
    }
    Some(path)
}

/// MCI takes volume on a 0..1000 scale.
fn mci_volume(percent: u8) -> u32 {
    u32::from(percent.min(100)) * 10
}

/// Start the adhan from the beginning. False if it could not start.
pub fn adhan(volume: u8) -> bool {
    if silent() {
        return false;
    }
    stop_adhan();
    let Some(path) = unpacked_adhan() else { return false };
    if mci(&format!("open \"{}\" type mpegvideo alias {ADHAN_ALIAS}", path.display())).is_none() {
        crate::log::debug("adhan: the media device would not open the recording");
        return false;
    }
    ADHAN_OPEN.store(true, Ordering::Relaxed);
    let _ = mci(&format!("setaudio {ADHAN_ALIAS} volume to {}", mci_volume(volume)));
    if mci(&format!("play {ADHAN_ALIAS} from 0")).is_none() {
        stop_adhan();
        return false;
    }
    if let Ok(mut run) = ADHAN_RUN.lock() {
        *run = Some(AdhanRun { started: Instant::now(), volume, finish: None });
    }
    true
}

/// Stop the adhan now (the tray's Stop adhan, a new adhan, quitting).
pub fn stop_adhan() {
    if let Ok(mut run) = ADHAN_RUN.lock() {
        *run = None;
    }
    if ADHAN_OPEN.swap(false, Ordering::Relaxed) {
        let _ = mci(&format!("stop {ADHAN_ALIAS}"));
        let _ = mci(&format!("close {ADHAN_ALIAS}"));
    }
}

/// The prayer was acknowledged: let the adhan play to at least
/// `ADHAN_MIN_SECONDS`, then fade it out. Call `adhan_step` to carry it
/// out; it says whether it still needs calling.
pub fn finish_adhan() {
    if let Ok(mut run) = ADHAN_RUN.lock() {
        if let Some(run) = run.as_mut() {
            run.finish.get_or_insert_with(Instant::now);
        }
    }
}

/// The acknowledged adhan's volume (1 = as set, 0 = stop) when it has
/// played `played` seconds, `since_ack` of them since the button: it
/// fades from `ADHAN_MIN_SECONDS` in, or from the button if that was later.
pub fn finishing_level(played: f64, since_ack: f64) -> f32 {
    let fade_from = crate::notification::ADHAN_MIN_SECONDS.max(played - since_ack);
    let fading = (played - fade_from).max(0.0);
    (1.0 - fading / crate::notification::ADHAN_FADE_SECONDS).clamp(0.0, 1.0) as f32
}

/// Advance an acknowledged adhan: keep it to its minimum, then fade it
/// out and stop it. True while there is more to do (call again soon).
pub fn adhan_step() -> bool {
    let (started, volume, finish) = match ADHAN_RUN.lock() {
        Ok(run) => match run.as_ref() {
            Some(r) => (r.started, r.volume, r.finish),
            None => return false,
        },
        Err(_) => return false,
    };
    if !adhan_active() {
        return false;
    }
    let Some(finish) = finish else { return false };
    let level = finishing_level(started.elapsed().as_secs_f64(), finish.elapsed().as_secs_f64());
    if level <= 0.0 {
        stop_adhan();
        return false;
    }
    if level < 1.0 {
        let _ = mci(&format!("setaudio {ADHAN_ALIAS} volume to {}", (mci_volume(volume) as f32 * level) as u32));
    }
    true
}

/// Asks the device whether the adhan still plays, and releases it once
/// the recording has finished by itself.
pub fn adhan_playing() -> bool {
    if !adhan_active() {
        return false;
    }
    let playing = mci(&format!("status {ADHAN_ALIAS} mode")).is_some_and(|mode| mode.eq_ignore_ascii_case("playing"));
    if !playing {
        stop_adhan();
    }
    playing
}

/// Cheap check (no device call): the adhan was started and not stopped.
pub fn adhan_active() -> bool {
    ADHAN_OPEN.load(Ordering::Relaxed)
}

pub fn set_adhan_volume(volume: u8) {
    if let Ok(mut run) = ADHAN_RUN.lock() {
        if let Some(run) = run.as_mut() {
            run.volume = volume;
        }
    }
    if adhan_active() {
        let _ = mci(&format!("setaudio {ADHAN_ALIAS} volume to {}", mci_volume(volume)));
    }
}

pub fn adhan_bytes() -> usize {
    ADHAN_MP3.len()
}

// ------------------------------------------------------------------- cues

/// A note: frequency (Hz), onset (s), how fast it fades (1/s), loudness,
/// and its overtones as (multiple of the frequency, relative loudness).
struct Note {
    hz: f32,
    at: f32,
    fade: f32,
    level: f32,
    overtones: &'static [(f32, f32)],
}

const GLASS: &[(f32, f32)] = &[(1.0, 1.0), (2.0, 0.22), (3.0, 0.06)];
const BELL: &[(f32, f32)] = &[(1.0, 1.0), (2.4, 0.42), (4.1, 0.18), (6.8, 0.07)];
const WOOD: &[(f32, f32)] = &[(1.0, 1.0), (4.0, 0.25), (10.0, 0.04)];

fn cue_notes(cue: Sound) -> Option<(f32, Vec<Note>)> {
    let note = |hz, at, fade, level, overtones| Note { hz, at, fade, level, overtones };
    Some(match cue {
        // Two soft glassy notes, a fifth apart, falling.
        Sound::Chime => (1.2, vec![note(1174.7, 0.0, 3.8, 0.30, GLASS), note(784.0, 0.18, 3.6, 0.30, GLASS)]),
        // One struck bell with a long tail.
        Sound::Bell => (1.8, vec![note(987.8, 0.0, 2.2, 0.34, BELL)]),
        // Two short rising droplets.
        Sound::Pop => (0.4, vec![note(660.0, 0.0, 24.0, 0.40, GLASS), note(990.0, 0.08, 24.0, 0.36, GLASS)]),
        // A quick wooden triad climbing up.
        Sound::Marimba => (
            1.0,
            vec![note(880.0, 0.0, 8.0, 0.28, WOOD), note(1108.7, 0.1, 8.0, 0.28, WOOD), note(1318.5, 0.2, 7.0, 0.30, WOOD)],
        ),
        Sound::Off | Sound::Windows => return None,
    })
}

/// Render a cue to samples in -1..1. Each partial fades a little faster
/// than the one below it, which keeps the attack bright and the tail soft.
fn render(cue: Sound) -> Option<Vec<f32>> {
    let (length, notes) = cue_notes(cue)?;
    let rate = SAMPLE_RATE as f32;
    let mut out = vec![0.0f32; (length * rate) as usize];
    for n in &notes {
        let first = (n.at * rate) as usize;
        for (i, sample) in out.iter_mut().enumerate().skip(first) {
            let t = (i - first) as f32 / rate;
            let attack = (t * 500.0).min(1.0);
            let mut v = 0.0;
            for (k, &(multiple, loudness)) in n.overtones.iter().enumerate() {
                let fade = n.fade * (1.0 + k as f32 * 0.8);
                v += (std::f32::consts::TAU * n.hz * multiple * t).sin() * loudness * (-t * fade).exp();
            }
            *sample += v * attack * n.level;
        }
    }
    Some(out)
}

/// A cue as a playable WAV (None for Off and Windows), built once.
pub fn wav(cue: Sound) -> Option<&'static [u8]> {
    static CACHE: [OnceLock<Option<Vec<u8>>>; 6] = [const { OnceLock::new() }; 6];
    let slot = Sound::ALL.iter().position(|s| *s == cue)?;
    CACHE[slot].get_or_init(|| render(cue).map(|s| pcm16_wav(&s))).as_deref()
}

/// Mono 16-bit PCM in a RIFF container.
fn pcm16_wav(samples: &[f32]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    let mut put = |bytes: &[u8]| out.extend_from_slice(bytes);
    put(b"RIFF");
    put(&(36 + data).to_le_bytes());
    put(b"WAVE");
    put(b"fmt ");
    put(&16u32.to_le_bytes());
    put(&1u16.to_le_bytes());
    put(&1u16.to_le_bytes());
    put(&SAMPLE_RATE.to_le_bytes());
    put(&(SAMPLE_RATE * 2).to_le_bytes());
    put(&2u16.to_le_bytes());
    put(&16u16.to_le_bytes());
    put(b"data");
    put(&data.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16).to_le_bytes());
    }
    out
}

/// Loudest sample of a WAV built here (0..1).
pub fn peak(wav: &[u8]) -> f32 {
    wav.get(44..)
        .unwrap_or_default()
        .chunks_exact(2)
        .map(|b| (f32::from(i16::from_le_bytes([b[0], b[1]])) / f32::from(i16::MAX)).abs())
        .fold(0.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_acknowledged_adhan_plays_its_minimum_then_fades() {
        // Pressed after 3 s: full volume until 10 s, then a short fade.
        assert_eq!(finishing_level(3.0, 0.0), 1.0);
        assert_eq!(finishing_level(9.9, 6.9), 1.0);
        let mid = finishing_level(10.8, 7.8);
        assert!(mid > 0.0 && mid < 1.0);
        assert_eq!(finishing_level(12.0, 9.0), 0.0);
        // Pressed after 40 s: the fade starts from the press.
        assert_eq!(finishing_level(40.0, 0.0), 1.0);
        assert!(finishing_level(40.8, 0.8) < 1.0);
        assert_eq!(finishing_level(42.0, 2.0), 0.0);
    }

    #[test]
    fn every_synthesised_cue_is_audible_and_never_clips() {
        for cue in [Sound::Chime, Sound::Bell, Sound::Pop, Sound::Marimba] {
            let bytes = wav(cue).expect("cue");
            assert_eq!(&bytes[..4], b"RIFF");
            let p = peak(bytes);
            assert!(p > 0.1 && p < 1.0, "{cue:?} peaks at {p}");
        }
        assert!(wav(Sound::Off).is_none());
        assert!(wav(Sound::Windows).is_none());
    }

    #[test]
    fn the_water_droplet_is_audible_and_unlike_every_chime() {
        let droplet = pcm16_wav(&render_droplet());
        let p = peak(&droplet);
        assert!(p > 0.1 && p < 1.0, "droplet peaks at {p}");
        for cue in [Sound::Chime, Sound::Bell, Sound::Pop, Sound::Marimba] {
            assert_ne!(Some(droplet.as_slice()), wav(cue), "{cue:?}");
        }
    }

    #[test]
    fn the_adhan_is_bundled() {
        assert!(adhan_bytes() > 100_000);
    }
}
