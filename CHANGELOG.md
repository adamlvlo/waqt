# Changelog

## 1.0.0 (2026-12-20)

The first public release.

- The Pill is the default notch for new installs, and the notch stays
  hidden until first-run setup is finished.
- The Media tab now shows whenever Media is switched on, so picking it
  in setup always adds it. Settings > Media > "Show the Media tab" can
  still hide it while nothing is playing.
- waqt.exe is about half the size. The city list, logo, fonts and
  licence notices are stored compressed and unpacked when first needed,
  and the code is built for size.
- While music plays, Waqt no longer redraws the notch 30 times a second
  unless the Media panel or the Pill's visualiser is on screen (about a
  sixth of the processor time it used before). It also skips its
  once-a-second redraw while the notch is hidden.

- Media > Sources shows Firefox's forks by name (Zen, LibreWolf,
  Waterfox, Floorp...) instead of a 16-digit ID, and the cover switcher
  counts them as browsers. Apps Waqt does not know by ID get the name
  Windows shows for them in the Start menu.
- When more than one app is playing, the Media module in the open notch
  shows a row of dots under the cover: white for the app shown, grey for
  the others. Click the cover to flip to the next one. Browsers and music
  or video players count; games are left out, even when they report their
  soundtrack to Windows.
- Lyrics are gone from the Media module, along with their settings and
  the lrclib.net lookups. Waqt now goes online only for the optional
  daily update check.
- Settings > Privacy opens the privacy policy and the open-source
  licences (`THIRD_PARTY_NOTICES.txt`, also installed next to the exe).
  The privacy policy now says plainly that your location and what you
  play never leave your PC.
- Settings > Prayer times, the About box and the installer say that
  prayer times are calculated and should be checked with your local
  mosque.
- Settings > Notch & layout has a "Beside the time" choice for the Pill:
  Off, Media, Water or Performance. Media shows the visualiser while
  something plays, Water a blue ring around a drop that fills
  anticlockwise as you drink towards the day's goal, and Performance a
  small line of the last 16 seconds of processor or memory use (your
  pick, under "Performance line"). The prayer ring on the left always
  stays.
- Settings > Modules now only switches modules on and off, and opens a
  list of the modules in the sidebar. Each one (Prayer Times, Media, Water,
  Performance) has its own settings page, and the list marks the ones
  that are off. The panel that showed what is playing is called the Media
  module everywhere.
- Performance has its own settings page under Modules: choose the
  processor and memory graphs, a 1, 5 or 15 minute history, and an alert
  when the processor stays above 80, 90 or 95% for a whole minute. It now
  measures only while the notch is open on its tab.
- The Water panel in the notch is redesigned: a real bottle with quarter
  marks and a dashed pace line, one large total with how far ahead or
  behind your pace you are (or when you reached your goal and in how many
  drinks), and a smaller week chart with the goal dashed across it and
  your daily average.
- An unanswered prayer warns once more 15 minutes before its time runs
  out (Fajr at sunrise, Dhuhr at Asr, Asr at Maghrib, Maghrib at Isha).
- A prayer reminder that sounded behind a full-screen app without
  showing waits for the app to close, and stays until answered or until
  the prayer's time is over.
- A water nudge left unanswered comes back once or twice, 15 minutes
  apart, with its own droplet sound so it never sounds like a prayer
  reminder. It waits while a full-screen app is in front.
- Prayer reminders show over full-screen games, not just borderless
  windows. An unanswered reminder rings again every 5 minutes, up to 4
  times, spreading across the screen at the end. Ctrl+Shift+Backspace
  answers it without leaving a game, and stepping away from the PC stops
  it. "Remind me again until I respond" in Settings turns it off.
- Every prayer reminder style has its own "going to pray" button and
  stays until it is pressed. The adhan plays at least 10 seconds before it
  fades, however quickly the button is pressed.
- The Indicator's edge lights go all the way round the screen and back to
  the notch, ring the bell again, and repeat until acknowledged. They are
  drawn in thin strips along the edge, so they cost little to keep going.
- Opening the notch on hover no longer flickers, and the settings window
  no longer flashes while it is resized or comes back from the Dock.
- Quieter labels in sentence case, no burst of colour on tab switches, and
  no bold weights.

## Preview (2026-12-15)

Waqt rebuilt from the ground up as its own prayer-first app.

- Prayer times worked out on your PC with the Moonsighting Committee
  method, for any city in the built-in list or any coordinates.
- Five reminder styles: Indicator (the ring becomes a bell and a soft
  green glow runs along the screen edge), Time (the pill drops and
  names the prayer), Prayer, Ambient and Immersive (the arcs repeat
  until the adhan stops).
- Triangle and Pill notch styles, with rings that fill in the same
  direction and one smooth open and close animation.
- Media tab with cover art, controls and synced lyrics.
- Water tab with a daily goal, an hourly chart and reminders.
- Performance tab for CPU and memory, off until you turn it on.
- A new settings window with Overview, Prayer times, Reminders, Adhan &
  audio, Appearance, Notch & layout, Modules, General and Privacy pages.
- New installer, privacy policy and user guide.
