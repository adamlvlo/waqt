# Waqt privacy policy

_Last updated: 20 December 2026_

Waqt is a desktop app for Windows. It has no accounts, no servers of its
own, no analytics, no advertising and no tracking. Nobody, including the
developer, receives any data about you from Waqt.

## In short

- **Your location stays on your PC.** Waqt uses it only to calculate
  prayer times, on your PC. It is never sent anywhere.
- **What you play stays on your PC.** The Media module reads what is
  playing from Windows so it can show and control it. That information is
  never saved to disk and never sent anywhere.
- **Waqt goes online for one thing only:** an optional daily check for a
  new version, which you can turn off.

## What stays on your PC

Waqt saves these in `%APPDATA%\Waqt`:

- your settings, including the city or coordinates you chose for prayer
  times;
- your water log;
- the list of apps that have played media on this PC, so you can switch
  any of them off in Settings > Modules > Media;
- `debug.log`, only if you start Waqt with `WAQT_DEBUG=1`. It records
  clicks and window events, nothing you type.

It also unpacks the adhan recording and the open-source licences to
`%LOCALAPPDATA%\Waqt`. Neither holds anything about you.

None of this leaves your PC. Settings > Privacy has a button that opens
the folder, and deleting it resets Waqt.

## Your location

If you press **Use my current location** during setup, Waqt asks Windows
for your position once and maps it to the nearest city in its built-in
list. Windows decides how it finds the position, and may use Microsoft's
location service, under Microsoft's privacy statement; Waqt itself sends
nothing. You can instead pick a city from the list or type coordinates. Either way the location is
kept only in your settings file and used only to calculate prayer times
on your PC. Prayer times, the Islamic date and the city search all work
offline.

## Media

To show what's playing, Waqt reads the title, artist, album, cover art,
playback position and the name of the app that is playing from Windows'
media controls. It holds this in memory only while Waqt runs. It is not
written to disk (apart from the app's name, as above) and is not sent
anywhere.

## What else Waqt reads on your PC

- **Performance:** total CPU and memory use, only while the notch is open
  on that tab, plus total CPU use in the background if you turn on the
  busy processor alert. Waqt doesn't look at individual programs.
- **Full screen:** whether the window in front is full screen, so Waqt can
  stay out of the way.

## When Waqt goes online

**Update check.** If **Check for updates** is on in Settings > General
(it is by default), Waqt asks GitHub once a day for the newest release of
Waqt at `api.github.com/repos/adamlvlo/waqt/releases/latest`. The request
sends nothing about you or your PC beyond what any web request carries
(your IP address). Waqt only compares the version number; nothing is
downloaded. Turn the switch off to stop it. GitHub's own privacy
statement applies to that request.

Waqt makes no other network requests.

## Children

Waqt collects no personal information from anyone, children included.

## Changes

If this policy changes, the new version will be published here with a new
date, and the change noted in the [changelog](CHANGELOG.md).

## Uninstalling

The uninstaller asks whether to delete `%APPDATA%\Waqt` as well.

## Contact

Open an issue at <https://github.com/adamlvlo/waqt/issues>.
