# Waqt user guide

Waqt keeps the next prayer one glance away. This guide covers every part
of it.

- [Getting started](#getting-started)
- [The notch](#the-notch)
- [Prayer times](#prayer-times)
- [Prayer reminders](#prayer-reminders)
- [Media](#media)
- [Water](#water)
- [Performance](#performance)
- [Settings](#settings)
- [Your data](#your-data)
- [Troubleshooting](#troubleshooting)

## Getting started

1. Run `WaqtSetup-<version>.exe`. It installs for your account only, so it
   doesn't ask for administrator rights.
2. On first start Waqt asks where you are. Type your city and pick it from
   the list. The list is built in, so this works offline.
3. The notch appears at the top or bottom of your screen, on the side away
   from the taskbar.

Waqt also adds a tray icon. Right-click it for Settings, About and Quit.

## The notch

There are two resting styles. Pick one in **Settings > Notch & layout**.

- **Triangle**: a small rounded point joined to the edge of the screen,
  with a ring that fills as the next prayer approaches.
- **Pill**: a floating capsule with the ring and the time. To the right
  of the time it shows one module, picked under **Beside the time**:
  - **Media**: small bars move while something plays.
  - **Water**: a blue ring around a drop fills anticlockwise as you drink
    towards the day's goal.
  - **Performance**: a small line traces the last 16 seconds of the
    processor or memory, with a dot on the latest reading. Pick which
    under **Performance line**.
  - **Off**: nothing beside the time.

  The module has to be switched on in **Settings > Modules** to show. In
  the last 15 minutes before a
  prayer it can show a countdown such as `Asr 12:40` (turn this on under
  **Prayer times > Countdown**).

Both prayer rings fill clockwise.

**Open and close.** Hover the notch to open it on the Prayer tab. Move the
pointer away to close it.

**Tabs.** Prayer Times, Media and Water are on to start with; Performance is
off. Click a tab or scroll the mouse wheel over the notch to switch. Turn
tabs on or off in **Settings > Modules**.

**Edge.** Choose top or bottom in **Settings > Notch & layout**, or drag
the notch with the right mouse button to the other edge.

**Full screen.** Waqt hides while a full-screen app or game is in front and
comes back when it leaves. Prayer reminders still show over it (turn off
**Show reminders over full-screen apps and games** to keep them to a
sound). A few games that take over the display only get the sound.

**Reminding you again.** If a prayer reminder goes unanswered, Waqt rings
it again every 5 minutes, up to 4 times, and the last two spread across the
screen. If it is still unanswered 15 minutes before the prayer's time
runs out, it warns once more. A reminder that was only heard behind a
full-screen app waits for the app to close. Press its "going to pray" button, or **Ctrl+Shift+Backspace** from
inside a game, to answer it. Walking away from the PC for a couple of
minutes also stops it, so it never chimes while you pray. Turn off
**Remind me again until I respond** in Settings to stop follow-ups.

**Make room.** With **Make room** on, a maximised window under the notch
leaves a thin gap for it.

## Prayer times

The Prayer tab shows Fajr, Sunrise, Dhuhr, Asr, Maghrib and Isha for today,
with the next prayer and how long until it.

- **Method**: the Moonsighting Committee method. Fajr and Isha use 18
  degrees with seasonal limits, Dhuhr is 5 minutes after noon and Maghrib 3
  minutes after sunset. Above 55 degrees latitude, Fajr and Isha use a
  seventh of the night.
- **Asr**: earlier (Shafi'i, Maliki, Hanbali) or later (Hanafi).
- **Adjust**: move any prayer up to 30 minutes earlier or later to match
  your mosque.
- **Location**: search the city list, or switch to manual and type a
  latitude, longitude and time zone. Your coordinates stay hidden on the
  page until you press **Show**.
- **Islamic date**: shows the Hijri date (Umm al-Qura) in the open notch.
  It turns over at Maghrib and can be moved up to two days either way.

Prayer times are calculated on your PC, not taken from a mosque's
timetable. They can differ from your local mosque by a few minutes, so
please check them with your mosque and use **Adjust** to match it.

Everything is worked out on your PC, so times are right with no internet.

## Prayer reminders

Turn each prayer's bell on in **Settings > Reminders**, and choose whether
the reminder comes on time or 5, 10 or 15 minutes early. An early reminder
is a quiet chime; the adhan plays only at the prayer time itself.

Choose how a reminder looks:

| Style | What you see | Its button |
| --- | --- | --- |
| Indicator | The ring turns into a bell. Two soft green lights run round the whole screen edge, cross at the bottom and come back to the notch, where the bell rings again. | A small chip under the triangle |
| Time | The pill grows into a capsule, drops a little and names the prayer. | A lime button inside the capsule |
| Prayer | A small card with the prayer and its time. | A full-width button under the card |
| Ambient | The Prayer card with a gentle light around the screen edge. | A quiet lime outline button |
| Immersive | The Prayer card with rings rippling out from the notch. | A solid lime button |

At prayer time the reminder stays, and its lights or ripples keep going,
until you press **I'm going to pray** (or **Going to pray** on the compact
styles). The adhan always plays for at least 10 seconds, however quickly
you press it, then fades out. To silence it at once, use **Stop adhan** in
the tray menu.

**Preview** shows the real effect on your screen, button included; press
Esc or the button to end it. If your PC was asleep at prayer time, Waqt
shows a quiet Prayer card when you come back instead.

**Settings > Adhan & audio** sets the adhan and its volume.

## Media

Shows what's playing in any app that uses Windows' media controls, such as
Spotify, a browser or the Media Player.

- Cover art, title, the track's artists and the app playing it. The seek
  bar, play button and Media tab take their colour from the cover.
- Play, pause, previous and next. Click or drag the seek bar to move
  through the track.
- Shuffle and repeat, for music apps that offer them.

## Water

- Pick your daily goal (1.5 to 3 litres) and your bottle (0.5 to 1.5 litres)
  in **Settings > Modules > Water**.
- **+ Drink** logs a typical drink of about 100 ml, and **+ Bottle** logs
  whatever is left in your bottle. **Undo** takes the last one back.
- Drinks come out of your bottle. Once it is empty, **Refill** fills it again.
- The bottle fills as you drink. A dashed line on it marks where your pace
  says you should be by now, and the line under the total says how far
  ahead or behind you are, or when you reached your goal.
- Bars on the right show the last seven days, today in blue, with your goal
  dashed across them and the average of the days you logged.
- Reminders come every so often until you reach your goal. Set how often
  with the **Remind every** slider (15 minutes to 2 hours) and the hours
  they may come between. **Drank** logs a drink and **Skip** waits for the
  next one. When the bottle is empty, the reminder asks you to refill it.
  **Stop reminders after goal is met** (on by default) ends them for the
  day once you reach your goal.

## Performance

Off until you turn it on in **Settings > Modules**. Shows total CPU and
memory use with a graph of the last 1, 5 or 15 minutes. Waqt measures only
while the notch is open on this tab, so the graph has gaps for the time it
was closed.

**Settings > Modules > Performance** picks which graphs show (at least one
stays on), how much history they cover, and an optional alert: a quiet
nudge once the processor has stayed above 80, 90 or 95% for a whole
minute. While that alert is on, Waqt keeps measuring the processor (not
memory) with the notch closed.

## Settings

Right-click the notch, or use the tray icon. The pages are:

- **Overview**: today's prayers at a glance.
- **Prayer times**: location, method, Asr, adjustments, Islamic date.
- **Reminders**: bells, timing and the reminder style.
- **Adhan & audio**: sound choices and volume.
- **Appearance** and **Notch & layout**: style, edge and make room.
- **Modules**: which tabs appear. Modules opens a list in the sidebar with a page for each module (Prayer Times, Media, Water, Performance), marked Off while it is switched off.
- **General**: start with Windows, 12 or 24-hour clock, the daily update
  check, quit.
- **Privacy**: what Waqt keeps and where, when it goes online,
  a button to open the data folder, the privacy policy and the
  open-source licences.

## Your data

Everything lives in `%APPDATA%\Waqt`. **Settings > Privacy > Open data
folder** opens it. Delete the folder while Waqt is closed to start fresh.
The uninstaller asks whether to delete it too.

## Troubleshooting

- **The notch is gone.** A full-screen window may be in front. Otherwise
  use the tray icon to open Settings.
- **Times are a few minutes off from my mosque.** Use the per-prayer
  adjustment in Settings > Prayer times.
- **Clicks behave oddly.** Start Waqt with the environment variable
  `WAQT_DEBUG=1`, reproduce the problem and attach `debug.log` from
  `%APPDATA%\Waqt` to a [bug report](https://github.com/adamlvlo/waqt/issues/new/choose).
