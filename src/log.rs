//! Opt-in diagnostics. With WAQT_DEBUG=1 in the environment, lines are
//! appended to debug.log in the data folder; otherwise nothing is written.

use std::io::Write;
use std::sync::OnceLock;

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("WAQT_DEBUG").is_ok_and(|v| v == "1"))
}

pub fn debug(line: impl AsRef<str>) {
    if !enabled() {
        return;
    }
    let path = crate::store::dir().join("debug.log");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{:.3} {}", crate::time::unix_now(), line.as_ref());
    }
}
