//! Offline GeoNames city index and deterministic search ranking.

use std::cmp::Reverse;
use std::sync::OnceLock;

/// The version 2 database `build.rs` makes from `data/cities.bin`:
/// tables of countries, regions and time zones, then one column per field.
const MAGIC: &[u8; 8] = b"WAQTCIT2";

#[derive(Clone, Copy, Debug)]
pub struct City {
    pub id: u32,
    pub name: &'static str,
    pub ascii_name: &'static str,
    pub country_code: &'static str,
    pub country: &'static str,
    pub region: &'static str,
    pub latitude: f64,
    pub longitude: f64,
    pub population: u64,
    pub timezone: &'static str,
}

impl City {
    pub fn label(self) -> String {
        if self.region.is_empty() {
            format!("{}, {}", self.name, self.country)
        } else {
            format!("{}, {}, {}", self.name, self.region, self.country)
        }
    }
}

fn take<'a>(data: &'a [u8], cursor: &mut usize, len: usize) -> &'a [u8] {
    let end = cursor.checked_add(len).expect("city database offset overflow");
    let bytes = data.get(*cursor..end).expect("truncated bundled city database");
    *cursor = end;
    bytes
}

fn u16_at(data: &[u8], cursor: &mut usize) -> u16 {
    u16::from_le_bytes(take(data, cursor, 2).try_into().unwrap())
}

fn u32_at(data: &[u8], cursor: &mut usize) -> u32 {
    u32::from_le_bytes(take(data, cursor, 4).try_into().unwrap())
}

fn varint_at(data: &[u8], cursor: &mut usize) -> u64 {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = take(data, cursor, 1)[0];
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return value;
        }
    }
    panic!("bad number in bundled city database")
}

fn degrees_at(data: &[u8], cursor: &mut usize) -> f64 {
    f64::from(u32_at(data, cursor) as i32) / 1e5
}

/// A NUL-terminated string.
fn text_at(data: &'static [u8], cursor: &mut usize) -> &'static str {
    let len = data[*cursor..].iter().position(|&b| b == 0).expect("unterminated text in bundled city database");
    let text = std::str::from_utf8(take(data, cursor, len)).expect("invalid UTF-8 in bundled city database");
    *cursor += 1;
    text
}

fn parse_database() -> Vec<City> {
    parse(crate::packed::cities())
}

fn parse(data: &'static [u8]) -> Vec<City> {
    let mut cursor = 0;
    assert_eq!(take(data, &mut cursor, MAGIC.len()), MAGIC, "wrong bundled city database format");
    let count = u32_at(data, &mut cursor) as usize;
    let countries: Vec<(&str, &str)> = (0..u32_at(data, &mut cursor)).map(|_| (text_at(data, &mut cursor), text_at(data, &mut cursor))).collect();
    let regions: Vec<(usize, &str)> = (0..u32_at(data, &mut cursor)).map(|_| (u16_at(data, &mut cursor) as usize, text_at(data, &mut cursor))).collect();
    let zones: Vec<&str> = (0..u32_at(data, &mut cursor)).map(|_| text_at(data, &mut cursor)).collect();
    let mut id = 0u32;
    let ids: Vec<u32> = (0..count)
        .map(|_| {
            id += varint_at(data, &mut cursor) as u32;
            id
        })
        .collect();
    let latitudes: Vec<f64> = (0..count).map(|_| degrees_at(data, &mut cursor)).collect();
    let longitudes: Vec<f64> = (0..count).map(|_| degrees_at(data, &mut cursor)).collect();
    let populations: Vec<u64> = (0..count).map(|_| varint_at(data, &mut cursor)).collect();
    let names: Vec<&str> = (0..count).map(|_| text_at(data, &mut cursor)).collect();
    let ascii: Vec<&str> = (0..count).map(|_| text_at(data, &mut cursor)).collect();
    let region_of: Vec<usize> = (0..count).map(|_| u16_at(data, &mut cursor) as usize).collect();
    let cities = (0..count)
        .map(|i| {
            let (country, region) = regions[region_of[i]];
            let (country_code, country) = countries[country];
            City {
                id: ids[i],
                name: names[i],
                ascii_name: if ascii[i].is_empty() { names[i] } else { ascii[i] },
                country_code,
                country,
                region,
                latitude: latitudes[i],
                longitude: longitudes[i],
                population: populations[i],
                timezone: zones[u16_at(data, &mut cursor) as usize],
            }
        })
        .collect();
    assert_eq!(cursor, data.len(), "trailing bytes in bundled city database");
    cities
}

pub fn all() -> &'static [City] {
    static CITIES: OnceLock<Vec<City>> = OnceLock::new();
    CITIES.get_or_init(parse_database)
}

pub fn by_id(id: u32) -> Option<City> {
    all().binary_search_by_key(&id, |city| city.id).ok().map(|index| all()[index])
}

fn fold_char(c: char, out: &mut String) {
    let replacement = match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'č' => "c",
        'ď' | 'đ' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' => "e",
        'ğ' => "g",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' => "i",
        'ł' => "l",
        'ñ' | 'ń' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => "o",
        'œ' => "oe",
        'ř' => "r",
        'ś' | 'š' | 'ş' => "s",
        'ť' => "t",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => "u",
        'ý' | 'ÿ' => "y",
        'ž' | 'ź' | 'ż' => "z",
        'ß' => "ss",
        _ => {
            out.push(c);
            return;
        }
    };
    out.push_str(replacement);
}

fn normalize(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.trim().to_lowercase().chars() {
        fold_char(c, &mut out);
    }
    out
}

/// Search exact names first, then prefixes, then substrings. Population breaks
/// ties so the best-known city is first without hiding namesakes.
pub fn search(query: &str, limit: usize) -> Vec<City> {
    let query = normalize(query);
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut matches = Vec::new();
    for &city in all() {
        let ascii = city.ascii_name.to_ascii_lowercase();
        let name = normalize(city.name);
        let country = normalize(city.country);
        let region = normalize(city.region);
        let combined = format!("{ascii} {region} {country}");
        let kind = if ascii == query || name == query {
            0
        } else if ascii.starts_with(&query) || name.starts_with(&query) {
            1
        } else if ascii.contains(&query) || name.contains(&query) || combined.contains(&query) {
            2
        } else {
            continue;
        };
        matches.push((kind, Reverse(city.population), city.ascii_name, city.id, city));
    }
    matches.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then_with(|| a.2.cmp(b.2)).then(a.3.cmp(&b.3)));
    matches.into_iter().take(limit).map(|entry| entry.4).collect()
}

pub fn legacy_city(name: &str, latitude: f64, longitude: f64) -> Option<City> {
    search(name, 20)
        .into_iter()
        .filter(|city| city.ascii_name.eq_ignore_ascii_case(name) || city.name.eq_ignore_ascii_case(name))
        .min_by(|a, b| {
            let da = (a.latitude - latitude).powi(2) + (a.longitude - longitude).powi(2);
            let db = (b.latitude - latitude).powi(2) + (b.longitude - longitude).powi(2);
            da.total_cmp(&db)
        })
}

/// Great-circle distance in kilometres.
pub fn distance_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let (dp, dl) = ((lat2 - lat1).to_radians(), (lon2 - lon1).to_radians());
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    6371.0 * 2.0 * a.sqrt().min(1.0).asin()
}

/// The city that best names a position: the nearest one, unless a better
/// known city is almost as close (prayer times barely differ over a few
/// kilometres, and a familiar name is easier to check).
pub fn nearest(latitude: f64, longitude: f64) -> Option<City> {
    if !(latitude.is_finite() && longitude.is_finite()) {
        return None;
    }
    let with_distance: Vec<(f64, City)> =
        all().iter().map(|&city| (distance_km(latitude, longitude, city.latitude, city.longitude), city)).collect();
    let closest = with_distance.iter().map(|(d, _)| *d).fold(f64::INFINITY, f64::min);
    if !closest.is_finite() || closest > 300.0 {
        return None;
    }
    let reach = closest * 1.5 + 15.0;
    with_distance
        .into_iter()
        .filter(|(d, _)| *d <= reach)
        .max_by(|a, b| a.1.population.cmp(&b.1.population).then(b.0.total_cmp(&a.0)))
        .map(|(_, city)| city)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_names_a_well_known_city_close_by() {
        // A point in central London.
        let city = nearest(51.5072, -0.1276).unwrap();
        assert_eq!(city.timezone, "Europe/London");
        assert!(distance_km(51.5072, -0.1276, city.latitude, city.longitude) < 30.0);
        // The middle of the Pacific has no city to name.
        assert!(nearest(-30.0, -140.0).is_none());
        assert!(nearest(f64::NAN, 0.0).is_none());
    }

    /// The packed database holds exactly what `data/cities.bin` holds,
    /// coordinates to within a metre or so.
    #[test]
    fn packed_database_matches_the_source_file() {
        let v1: &[u8] = include_bytes!("data/cities.bin");
        fn num(v1: &[u8], at: &mut usize, n: usize) -> u64 {
            let mut b = [0u8; 8];
            b[..n].copy_from_slice(&v1[*at..*at + n]);
            *at += n;
            u64::from_le_bytes(b)
        }
        let mut at = 14;
        assert_eq!(&v1[..8], b"WAQTCITY");
        assert_eq!(all().len() as u64, { let mut c = 10; num(v1, &mut c, 4) });
        for city in all() {
            assert_eq!(num(v1, &mut at, 4) as u32, city.id);
            assert!((f64::from_bits(num(v1, &mut at, 8)) - city.latitude).abs() < 1e-5, "{}", city.id);
            assert!((f64::from_bits(num(v1, &mut at, 8)) - city.longitude).abs() < 1e-5, "{}", city.id);
            assert_eq!(num(v1, &mut at, 8), city.population);
            for field in [city.name, city.ascii_name, city.country_code, city.country, city.region, city.timezone] {
                let len = num(v1, &mut at, 2) as usize;
                assert_eq!(std::str::from_utf8(&v1[at..at + len]).unwrap(), field, "{}", city.id);
                at += len;
            }
        }
        assert_eq!(at, v1.len());
    }

    #[test]
    fn bundled_snapshot_has_the_documented_record_count() {
        assert_eq!(all().len(), 34_246);
        assert!(all().windows(2).all(|pair| pair[0].id < pair[1].id));
    }

    #[test]
    fn london_namesakes_are_distinguishable_and_population_ranked() {
        let found = search("London", 10);
        assert_eq!(found[0].id, 2_643_743);
        assert_eq!(found[0].label(), "London, England, United Kingdom");
        let ontario = found.iter().find(|city| city.id == 6_058_560).unwrap();
        assert_eq!(ontario.label(), "London, Ontario, Canada");
        assert!(found[0].population > ontario.population);
        assert_eq!(search("London Ontario", 1)[0].id, 6_058_560);
    }

    #[test]
    fn search_is_partial_case_insensitive_and_diacritic_friendly() {
        assert_eq!(search("lonD", 1)[0].id, 2_643_743);
        assert_eq!(search("québec", 1)[0].ascii_name, "Quebec");
    }

    #[test]
    fn exact_and_prefix_matches_beat_substrings() {
        let found = search("York", 10);
        assert!(found[0].ascii_name.eq_ignore_ascii_case("York"));
        let prefix = search("Lond", 5);
        assert!(prefix.iter().all(|city| normalize(city.ascii_name).starts_with("lond")));
    }

    #[test]
    fn missing_and_empty_queries_have_no_results() {
        assert!(search("", 5).is_empty());
        assert!(search("city-that-does-not-exist-xyz", 5).is_empty());
    }
}
