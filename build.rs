//! Packs the large bundled data before it is embedded in waqt.exe: the
//! city database is re-laid out in columns, and it, the logo bitmaps, the
//! fonts and the licence notices are deflated. `src/packed.rs` unpacks
//! each once, the first time it is needed. The files in the repository
//! stay as they are, so the tools that make them need no change.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use miniz_oxide::deflate::compress_to_vec;

#[path = "build/winres.rs"]
mod winres;

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    for (source, packed) in [
        ("assets/branding/wordmark.bin", "wordmark.z"),
        ("assets/fonts/Outfit-VariableFont_wght.ttf", "outfit.z"),
        ("assets/fonts/Manrope-VariableFont_wght.ttf", "manrope.z"),
        ("THIRD_PARTY_NOTICES.txt", "notices.z"),
    ] {
        write_packed(&out, packed, &read(source));
    }
    write_packed(&out, "cities.z", &columns(&read("src/prayer/data/cities.bin")));
    winres::embed(&out, "assets/branding/Waqt.ico");
}

fn read(path: &str) -> Vec<u8> {
    println!("cargo:rerun-if-changed={path}");
    fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn write_packed(out: &Path, name: &str, bytes: &[u8]) {
    fs::write(out.join(name), compress_to_vec(bytes, 10)).unwrap_or_else(|e| panic!("{name}: {e}"));
}

/// One record of the version 1 city file `tools/generate_geonames.ps1` writes.
struct City {
    id: u32,
    latitude: f64,
    longitude: f64,
    population: u64,
    name: String,
    ascii_name: String,
    country_code: String,
    country: String,
    region: String,
    timezone: String,
}

fn parse_v1(data: &[u8]) -> Vec<City> {
    let mut at = 0usize;
    let mut take = |n: usize| {
        let bytes = &data[at..at + n];
        at += n;
        bytes
    };
    assert_eq!(take(8), b"WAQTCITY", "wrong city database format");
    assert_eq!(u16::from_le_bytes(take(2).try_into().unwrap()), 1, "unsupported city database version");
    let count = u32::from_le_bytes(take(4).try_into().unwrap()) as usize;
    let mut cities = Vec::with_capacity(count);
    for _ in 0..count {
        let id = u32::from_le_bytes(take(4).try_into().unwrap());
        let latitude = f64::from_le_bytes(take(8).try_into().unwrap());
        let longitude = f64::from_le_bytes(take(8).try_into().unwrap());
        let population = u64::from_le_bytes(take(8).try_into().unwrap());
        let mut text = || {
            let len = u16::from_le_bytes(take(2).try_into().unwrap()) as usize;
            String::from_utf8(take(len).to_vec()).expect("UTF-8 in city database")
        };
        let (name, ascii_name, country_code, country, region, timezone) = (text(), text(), text(), text(), text(), text());
        cities.push(City { id, latitude, longitude, population, name, ascii_name, country_code, country, region, timezone });
    }
    assert_eq!(at, data.len(), "trailing bytes in city database");
    assert!(cities.windows(2).all(|p| p[0].id < p[1].id), "city ids must ascend");
    cities
}

fn varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn text(out: &mut Vec<u8>, s: &str) {
    assert!(!s.contains('\0'), "NUL in city text");
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

/// Version 2, which `src/prayer/cities.rs` reads: tables of countries,
/// regions and time zones, then one column per field so like sits next to
/// like and deflates well. Strings end in NUL. Coordinates are
/// hundred-thousandths of a degree (about a metre).
fn columns(v1: &[u8]) -> Vec<u8> {
    let cities = parse_v1(v1);
    let mut countries: BTreeMap<&str, &str> = BTreeMap::new();
    let mut regions: BTreeMap<(&str, &str), ()> = BTreeMap::new();
    let mut zones: BTreeMap<&str, ()> = BTreeMap::new();
    for c in &cities {
        if let Some(name) = countries.insert(&c.country_code, &c.country) {
            assert_eq!(name, c.country, "one name per country code");
        }
        regions.insert((&c.country_code, &c.region), ());
        zones.insert(&c.timezone, ());
    }
    let country_index: BTreeMap<&str, usize> = countries.keys().enumerate().map(|(i, k)| (*k, i)).collect();
    let region_index: BTreeMap<(&str, &str), usize> = regions.keys().enumerate().map(|(i, k)| (*k, i)).collect();
    let zone_index: BTreeMap<&str, usize> = zones.keys().enumerate().map(|(i, k)| (*k, i)).collect();
    assert!(regions.len() <= u16::MAX as usize && zones.len() <= u16::MAX as usize);

    let mut out = b"WAQTCIT2".to_vec();
    out.extend_from_slice(&(cities.len() as u32).to_le_bytes());
    out.extend_from_slice(&(countries.len() as u32).to_le_bytes());
    for (code, name) in &countries {
        text(&mut out, code);
        text(&mut out, name);
    }
    out.extend_from_slice(&(regions.len() as u32).to_le_bytes());
    for (code, region) in regions.keys() {
        out.extend_from_slice(&(country_index[code] as u16).to_le_bytes());
        text(&mut out, region);
    }
    out.extend_from_slice(&(zones.len() as u32).to_le_bytes());
    for zone in zones.keys() {
        text(&mut out, zone);
    }
    let mut previous = 0;
    for c in &cities {
        varint(&mut out, u64::from(c.id - previous));
        previous = c.id;
    }
    let degrees = |d: f64| {
        assert!(d.is_finite() && d.abs() <= 180.0);
        (d * 1e5).round() as i32
    };
    for c in &cities {
        out.extend_from_slice(&degrees(c.latitude).to_le_bytes());
    }
    for c in &cities {
        out.extend_from_slice(&degrees(c.longitude).to_le_bytes());
    }
    for c in &cities {
        varint(&mut out, c.population);
    }
    for c in &cities {
        text(&mut out, &c.name);
    }
    // Empty when the ASCII name is the name.
    for c in &cities {
        text(&mut out, if c.ascii_name == c.name { "" } else { &c.ascii_name });
    }
    for c in &cities {
        out.extend_from_slice(&(region_index[&(c.country_code.as_str(), c.region.as_str())] as u16).to_le_bytes());
    }
    for c in &cities {
        out.extend_from_slice(&(zone_index[c.timezone.as_str()] as u16).to_le_bytes());
    }
    out
}
