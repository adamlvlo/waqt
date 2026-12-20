<p align="center"><img src="assets/branding/Waqt Icon.svg" width="96" alt=""></p>

<h1 align="center">Waqt</h1>

<p align="center">Prayer times that live quietly at the edge of your Windows screen.</p>

<p align="center">
  <a href="https://github.com/adamlvlo/waqt/releases/latest"><b>Download for Windows</b></a>
  &nbsp;·&nbsp; <a href="docs/USER_GUIDE.md">User guide</a>
  &nbsp;·&nbsp; <a href="CHANGELOG.md">What's new</a>
</p>

<p align="center"><img src="docs/screenshots/hero.png" width="820" alt="Waqt's welcome screen"></p>

Waqt sits as a small notch at the top or bottom of your screen. A ring
around it fills as the next prayer gets closer. When the time comes, Waqt
tells you in the style you choose, from a gentle glow to the full adhan,
and then gets out of the way again.

## The notch

Hover the notch to open it. Scroll to move between prayer times, media,
water and performance.

<p align="center">
  <img src="docs/screenshots/notch-prayer.png" width="570" alt="The notch open on Prayer Times, with the next prayer, a countdown and today's times">
</p>
<p align="center">
  <img src="docs/screenshots/notch-water.png" width="570" alt="The notch open on Water, with a bottle filling towards the day's goal and a chart of the week">
</p>

## Reminders that wait for you

Each reminder stays until you press "Going to pray". Pick a bell with
lights that run round your screen, a capsule that drops from the notch, or
a prayer card with a soft glow or rippling rings, with or without the adhan.

<p align="center">
  <img src="docs/screenshots/reminder-pill.png" width="320" alt="A slim reminder: Asr, time to pray, with a Going to pray button">
  &nbsp;&nbsp;
  <img src="docs/screenshots/reminder-card.png" width="264" alt="A reminder card for Asr with an I'm going to pray button">
</p>

## What it does

- **Prayer times, worked out on your PC.** Fajr, Sunrise, Dhuhr, Asr,
  Maghrib and Isha for any city in the built-in list, or any coordinates
  you type. Moonsighting Committee method, Shafi'i or Hanafi Asr, and a
  minute-by-minute adjustment for each prayer to match your mosque.
- **Reminders your way.** Indicator, Time, Prayer, Ambient or
  Immersive, on time or up to 15 minutes early, with or without the adhan.
- **Islamic date.** Umm al-Qura, turning over at Maghrib, with a day
  adjustment for your local sighting.
- **Media.** What's playing, with cover art and controls.
- **Water.** A daily goal, one-click drinks, a seven-day chart and gentle nudges
  when you fall behind.
- **Performance.** CPU and memory at a glance. Off until you turn it on.

Everything is in one settings window, and Waqt works fully offline except
for a daily update check you can turn off.

<table>
  <tr>
    <td><img src="docs/screenshots/settings-overview.png" alt="Settings, Overview: the next prayer and today's times"></td>
    <td><img src="docs/screenshots/settings-reminders.png" alt="Settings, Reminders: which prayers remind you and how"></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/settings-notch.png" alt="Settings, Notch and layout: Triangle or Pill, and which edge"></td>
    <td><img src="docs/screenshots/settings-water.png" alt="Settings, Water: bottle size, daily goal and reminders"></td>
  </tr>
</table>

## Install

Get the [latest release](https://github.com/adamlvlo/waqt/releases/latest)
and pick one:

- **`WaqtSetup-<version>.exe`**, the installer. Adds Waqt to the Start menu,
  can open it when you sign in and comes with an uninstaller. No administrator
  rights needed.
- **`Waqt-<version>-portable.exe`**, a single exe to run from anywhere.
  Nothing is installed; your settings still live in `%APPDATA%\Waqt`.

Waqt runs on Windows 10 and 11 (64-bit).

Waqt isn't code-signed yet, so Windows SmartScreen may say it "protected
your PC" the first time. Click **More info**, then **Run anyway**. Each
release lists SHA-256 checksums in `SHA256SUMS.txt` if you want to check
your download.

## Using it

Hover the notch to open it, scroll to change tabs, and right-click it for
Settings. The [user guide](docs/USER_GUIDE.md) covers every part.

## Build from source

You need Rust (stable) on Windows.

```powershell
cargo run --release           # run it
cargo test                    # unit tests
.\build.ps1                   # exe, self-test and installer (needs Inno Setup 6)
```

`waqt.exe --selftest` checks the notch, the tabs and the reminders in a
scratch data folder and writes `selftest.txt`.

## Privacy

Your settings, location and water log stay in `%APPDATA%\Waqt`, and what
you play never leaves your PC. There are no accounts and no analytics. See
[PRIVACY.md](PRIVACY.md).

## Prayer times disclaimer

Prayer times are calculated on your PC from your location and the method
you choose. They can differ from your local mosque by a few minutes, so
please check them with your mosque and use the per-prayer adjustment in
Settings > Prayer times to match it.

## Credits

- Fonts: [Outfit](https://github.com/Outfitio/Outfit-Fonts) and
  [Manrope](https://github.com/sharanda/manrope), SIL Open Font License.
- City list: [GeoNames](https://www.geonames.org/), CC BY 4.0.
- Adhan: recited by Aaqib Azeez,
  [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:The_Adhan_-_Muslim_Call_to_Prayer_-_Aaqib_Azeez.mp3),
  CC0 1.0 (public domain). See [assets/sounds/README.md](assets/sounds/README.md).
- Umm al-Qura month lengths: [hijridate](https://github.com/dralshehri/hijridate), MIT.

Every bundled font, data file, recording and Rust crate is listed with its
licence in [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt), which is
also built into the app (Settings > Privacy > Open-source licences).
Regenerate it with `tools/generate_notices.ps1` after changing
dependencies.

## Licence

Copyright (c) 2026 Adam Mohammed. All rights reserved.

Waqt is source-available: the code is public so anyone can read it, learn
from it and check what it does, and you may download and use the official
releases. It is not open source, so copying, modifying or redistributing it
needs written permission. See [LICENSE](LICENSE).

Bundled fonts, data and libraries keep their own licences, listed in
[THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).
