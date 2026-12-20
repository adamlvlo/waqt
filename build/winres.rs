//! Writes Waqt's Windows resources (the app icon and the version details
//! shown in the exe's Properties) as a compiled `.res` file and hands it to
//! the MSVC linker, so no resource compiler is needed and a plain
//! `cargo build` already gives the exe its icon.
//!
//! Formats, from the Win32 documentation: a `.res` file is a list of
//! entries, each a 32-byte header (numeric type and name) followed by its
//! data, all aligned to four bytes. Icons are split into one RT_ICON per
//! image plus an RT_GROUP_ICON that lists them. RT_VERSION holds a
//! VS_VERSIONINFO tree.

use std::fs;
use std::path::Path;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const LANG_EN_US: u16 = 0x0409;

/// Embeds `icon` and the package's version details into the binaries.
pub fn embed(out_dir: &Path, icon: &str) {
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-changed=build/winres.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let ico = fs::read(icon).unwrap_or_else(|e| panic!("{icon}: {e}"));
    let mut res = ResFile::default();
    add_icon(&mut res, &ico);
    res.push(RT_VERSION, 1, LANG_EN_US, &version_info());
    let path = out_dir.join("waqt.res");
    fs::write(&path, &res.bytes).expect("write waqt.res");
    println!("cargo:rustc-link-arg-bins={}", path.display());
}

#[derive(Default)]
struct ResFile {
    bytes: Vec<u8>,
}

impl ResFile {
    fn push(&mut self, kind: u16, id: u16, lang: u16, data: &[u8]) {
        if self.bytes.is_empty() {
            // Every .res file opens with an empty entry that marks it as 32-bit.
            self.header(0, 0xFFFF, 0xFFFF, 0, 0);
        }
        self.header(
            data.len() as u32,
            0xFFFF | (u32::from(kind) << 16),
            0xFFFF | (u32::from(id) << 16),
            0x1030,
            lang,
        );
        self.bytes.extend_from_slice(data);
        align4(&mut self.bytes);
    }

    /// DataSize, HeaderSize, TYPE and NAME as ordinals, DataVersion,
    /// MemoryFlags, LanguageId, Version and Characteristics.
    fn header(&mut self, size: u32, kind: u32, name: u32, flags: u16, lang: u16) {
        let b = &mut self.bytes;
        for word in [size, 32, kind, name, 0] {
            b.extend_from_slice(&word.to_le_bytes());
        }
        b.extend_from_slice(&flags.to_le_bytes());
        b.extend_from_slice(&lang.to_le_bytes());
        b.extend_from_slice(&[0; 8]);
    }
}

fn align4(b: &mut Vec<u8>) {
    b.resize(b.len().next_multiple_of(4), 0);
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// An .ico file is a 6-byte ICONDIR, then a 16-byte entry per image that
/// ends in the image's size and offset. The group resource keeps the first
/// 12 bytes of each entry and swaps the offset for the RT_ICON id.
fn add_icon(res: &mut ResFile, ico: &[u8]) {
    let count = u16_at(ico, 4);
    let mut group = Vec::with_capacity(6 + 14 * count as usize);
    group.extend_from_slice(&ico[..6]);
    for k in 0..count {
        let entry = 6 + 16 * k as usize;
        let (len, offset) = (u32_at(ico, entry + 8) as usize, u32_at(ico, entry + 12) as usize);
        let id = k + 1;
        res.push(RT_ICON, id, 0, &ico[offset..offset + len]);
        group.extend_from_slice(&ico[entry..entry + 12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    res.push(RT_GROUP_ICON, 1, 0, &group);
}

/// One VS_VERSIONINFO node: its length, the length of its value (in words
/// for text, bytes otherwise), whether the value is text, a UTF-16 key,
/// then the value and the children, each starting on a 4-byte boundary.
fn node(key: &str, value: &[u8], value_len: usize, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0u8; 6];
    for unit in key.encode_utf16().chain([0]) {
        b.extend_from_slice(&unit.to_le_bytes());
    }
    align4(&mut b);
    b.extend_from_slice(value);
    for child in children {
        align4(&mut b);
        b.extend_from_slice(child);
    }
    let total = b.len() as u16;
    b[0..2].copy_from_slice(&total.to_le_bytes());
    b[2..4].copy_from_slice(&(value_len as u16).to_le_bytes());
    b[4..6].copy_from_slice(&u16::from(text).to_le_bytes());
    b
}

fn string_entry(key: &str, value: &str) -> Vec<u8> {
    let units: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
    node(key, &bytes, units.len(), true, &[])
}

fn version_info() -> Vec<u8> {
    let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    let part = |name: &str| -> u32 { std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(0) };
    let (major, minor, patch) = (
        part("CARGO_PKG_VERSION_MAJOR"),
        part("CARGO_PKG_VERSION_MINOR"),
        part("CARGO_PKG_VERSION_PATCH"),
    );
    let high = major << 16 | minor;
    let low = patch << 16;

    // VS_FIXEDFILEINFO: signature, structure version, file and product
    // versions, flag mask and flags, NT Windows, an application, no subtype
    // and no date.
    let fixed: Vec<u8> = [0xFEEF_04BD, 0x0001_0000, high, low, high, low, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0]
        .iter()
        .flat_map(|w: &u32| w.to_le_bytes())
        .collect();

    let year = 2026;
    let strings = [
        ("CompanyName", "adamlvlo".to_owned()),
        ("FileDescription", "Waqt".to_owned()),
        ("FileVersion", version.clone()),
        ("InternalName", "waqt".to_owned()),
        ("LegalCopyright", format!("Copyright (C) {year} Adam Mohammed. All rights reserved.")),
        ("OriginalFilename", "waqt.exe".to_owned()),
        ("ProductName", "Waqt".to_owned()),
        ("ProductVersion", version),
    ];
    let table: Vec<Vec<u8>> = strings.iter().map(|(k, v)| string_entry(k, v)).collect();
    // US English, Unicode (code page 1200).
    let string_file_info = node("StringFileInfo", &[], 0, true, &[node("040904b0", &[], 0, true, &table)]);
    let translation = [LANG_EN_US.to_le_bytes(), 1200u16.to_le_bytes()].concat();
    let var_file_info = node("VarFileInfo", &[], 0, true, &[node("Translation", &translation, 4, false, &[])]);
    node("VS_VERSION_INFO", &fixed, fixed.len(), false, &[string_file_info, var_file_info])
}
