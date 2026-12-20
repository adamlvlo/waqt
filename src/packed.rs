//! Data that `build.rs` deflated before it was embedded in the exe, which
//! keeps waqt.exe small. Each piece is inflated once, when first needed,
//! and then kept for the rest of the run.

use std::sync::OnceLock;

macro_rules! packed {
    ($name:ident, $file:literal) => {
        pub fn $name() -> &'static [u8] {
            static BYTES: OnceLock<Box<[u8]>> = OnceLock::new();
            BYTES.get_or_init(|| inflate(include_bytes!(concat!(env!("OUT_DIR"), "/", $file))))
        }
    };
}

packed!(cities, "cities.z");
packed!(wordmark, "wordmark.z");
packed!(outfit, "outfit.z");
packed!(manrope, "manrope.z");
packed!(notices_bytes, "notices.z");

/// The licence notices as text.
pub fn notices() -> &'static str {
    std::str::from_utf8(notices_bytes()).expect("notices are UTF-8")
}

fn inflate(packed: &[u8]) -> Box<[u8]> {
    // Built into the exe by build.rs, so it cannot be damaged on disk.
    miniz_oxide::inflate::decompress_to_vec(packed).expect("bundled data inflates").into_boxed_slice()
}
