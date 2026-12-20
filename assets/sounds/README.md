# Sounds

## adhan.mp3

The adhan recited by Aaqib Azeez.

- Source: Wikimedia Commons,
  https://commons.wikimedia.org/wiki/File:The_Adhan_-_Muslim_Call_to_Prayer_-_Aaqib_Azeez.mp3
- Uploaded by the Commons user Atcovi as their own work (2020-12-23), with
  the latest revision uploaded 2025-12-11. Atcovi publishes Aaqib Azeez's
  recitations on Commons and maintains the
  [category for them](https://commons.wikimedia.org/wiki/Category:Recitations_of_the_Qur%27an_by_Aaqib_Azeez),
  which states that the recitations are released under CC0 and are not
  registered with YouTube Content ID.
- Licence: CC0 1.0 Universal (public domain dedication),
  https://creativecommons.org/publicdomain/zero/1.0/
  No attribution is required; Waqt credits the reciter anyway, as the
  category page asks.
- Original file: 1,448,294 bytes, SHA-256
  `0faa59e2028bbb2f60a670b53ec89ffcf628f3c195b43fb41d9bdbc99000c1b3`
  (86.5 s, stereo, 44.1 kHz).
- Bundled file: mixed to mono, loudness-normalised to -16 LUFS (true peak
  -1.5 dBFS, ffmpeg `loudnorm`, two-pass, linear), a 1 s fade-out at the end,
  re-encoded at 64 kbps with metadata stripped. SHA-256
  `f0f8bee918eab56fb36937f45f4bf40ef6bb08776ef0c4cda0f82b45015c47da`.

It is embedded in the exe (`src/sound.rs`) and unpacked once to
`%LOCALAPPDATA%\Waqt\sounds`.

To use a different recording, replace the file, record its source and
licence here, and bump `ADHAN_FILE` in `src/sound.rs` so the new copy is
unpacked.
