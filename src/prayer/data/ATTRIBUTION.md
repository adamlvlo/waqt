# Offline city data

Waqt's bundled city index is derived from the GeoNames geographical database.

- Source: https://download.geonames.org/export/dump/
- Files: `cities15000.zip`, `countryInfo.txt`, `admin1CodesASCII.txt`
- Snapshot: 2026-11-18 (GeoNames dump timestamps)
- Generated records: 34,246
- Bundled file: `cities.bin` (3,152,004 bytes)
- Bundled file SHA-256: `CBF2CED7AF25BB648540EA4EC0722F33C09AF73D30859A749694B6834883145F`
- Generation command: `powershell -ExecutionPolicy Bypass -File tools/generate_geonames.ps1`
- `cities15000.zip` SHA-256: `8A91BB932BB4561796CDD0B5B97506E821493ACAE970C7DB9D888A4E518D18B1`
- `countryInfo.txt` SHA-256: `79F8F59EA01CBB40438BF1856DD6C2FF201F03F8FC72D0530B2646AAF603EF04`
- `admin1CodesASCII.txt` SHA-256: `2E4867F5397ACB056EA26377601B57AF37CB4C81399770225018E9E439E91AD3`

GeoNames data is licensed under the Creative Commons Attribution 4.0
International licence: https://creativecommons.org/licenses/by/4.0/

GeoNames supplies the data as-is, without a warranty of accuracy, timeliness,
or completeness. Redistributions of the bundled database must retain this
attribution and a link to the CC BY 4.0 licence. Waqt's own copyright does not
replace the GeoNames licence for the derived city data.
