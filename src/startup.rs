//! "Start with Windows": a value under the current user's Run key that
//! points at this exe.

use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::*;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE: PCWSTR = w!("Waqt");

fn this_exe() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
}

/// The command line stored under the Run key, if any.
fn stored_command() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut bytes)) }
        .ok()
        .ok()?;
    let chars = (bytes as usize / 2).min(buf.len());
    let text = String::from_utf16_lossy(&buf[..chars]);
    Some(text.trim_end_matches('\0').to_owned())
}

pub fn enabled() -> bool {
    stored_command().is_some()
}

/// The startup entry launches this very exe (a second copy elsewhere
/// must not switch the installed one off).
pub fn points_here() -> bool {
    stored_command().is_some_and(|cmd| cmd.trim().trim_matches('"').eq_ignore_ascii_case(&this_exe()))
}

pub fn set(on: bool) {
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, RUN_KEY, 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut key, None)
            .is_err()
        {
            return;
        }
        if on {
            let command: Vec<u16> = format!("\"{}\"", this_exe()).encode_utf16().chain([0]).collect();
            let raw = std::slice::from_raw_parts(command.as_ptr().cast::<u8>(), command.len() * 2);
            let _ = RegSetValueExW(key, VALUE, 0, REG_SZ, Some(raw));
        } else {
            let _ = RegDeleteValueW(key, VALUE);
        }
        let _ = RegCloseKey(key);
    }
}
