# AstroDeck GPUI experiment

This is an early standalone GPUI window, not a replacement for AstroDeck. It
currently shows a clock, a basic weather forecast, system media controls on
Windows, a VS Code / Cursor shortcut page, and a system statistics view. Its
partial Settings page changes tray startup, Windows sign-in startup,
fullscreen and taskbar options, temperature units, clock color presets and
custom hex colors, and
visibility of the available apps. F11 toggles fullscreen and Escape exits it.
It supports clock digit outlines, custom clock colors and backgrounds, and a
custom Home weather-card color. The outline color and width are adjustable in
Settings. On Windows
it can start in the tray, reopen on left-click, and
hide there when the window is closed. It loads external grid plugins from
`~/AstroDeck/plugins` at startup and can execute their declarative open and
launch actions and display raster or SVG button images. Built-in integration actions, automatic scene
switching, and live plugin reload are not yet supported. System media currently
supports title, artist, artwork, previous/play/next, timed seeking, and system
volume on Windows. Sliders and non-Windows media support are still missing.
YouTube Music can search, save songs to the existing guest library, play songs
with cover art, basic transport, seeking, shuffle, like and volume controls, and create,
rename, and delete guest playlists.
The full YouTube player layout is not yet available in GPUI. The experimental Spotify page can connect an
account, browse and pin playlists, create playlists, add the current track to a
playlist, and offer basic playback,
seeking, shuffle, like, lyrics, and volume controls. It can show Spotify's queue
and edit AstroDeck's local queue.
The full player layout is not yet ported. Spotify Settings can choose official or
custom client authentication and save a developer Client ID. Sign-in and playback
have not yet been verified in a live account.
Weather uses the existing GeoJS and Open-Meteo providers. Home settings can
search for a place and choose a result, or return to device location. The browser
geolocation fallback and animated backgrounds are not yet ported. Its appearance
is not yet a match for the Tauri app. The forecast view separates current
conditions and each forecast day into cards. Scene backgrounds can be selected
from Settings; GPUI renders still gradients for the supported presets. The
animated shader backgrounds are not ported. Keep using the existing app for
normal operation.

Settings writes preserve unrelated JSON fields, but the GPUI and Tauri apps do
not coordinate simultaneous preference, guest-library, or Spotify data writes.
Avoid using the same settings or music services in both at the same time. Most
appearance and integration settings are not yet available in GPUI. The GPUI
Windows startup entry is separate from Tauri's;
enabling or disabling it does not change the Tauri entry. Debug builds cannot
be added to startup.

The editor page sends Windows default VS Code shortcuts to a verified VS Code
or Cursor window. Custom keybindings or keyboard layouts can change their effect;
editor shortcuts on other platforms are not yet implemented.

The experimental Teams page connects to the local Teams device API only while
open and uses a separate GPUI pairing token. Settings can enable the Teams
device API and show its configuration path. It shows connection, meeting, mute,
camera, hand, sharing, recording, and unread chat state, and reflects active
call controls. Enable the device API using the
existing AstroDeck settings and approve the GPUI pairing request in Teams.
Available meeting actions depend on Teams permissions. Calendar and Activity
focus Teams and send the same Ctrl+4 / Ctrl+1 shortcuts on Windows. Screen
sharing can be stopped from the GPUI page when Teams grants that permission. The new page has
not yet been verified in a live meeting.

Run with `cargo run --manifest-path apps/astrodeck-gpui/Cargo.toml` from the
repository root. Do not use it for performance comparisons until it implements
equivalent functionality and visuals.

## Windows resource comparison

Once both builds cover the same screens and interactions, run the repeatable
process-tree sampler from an interactive Windows session:

```powershell
./scripts/compare-desktop-performance.ps1 `
  -TauriExecutable ./src-tauri/target/release/astrodeck.exe `
  -GpuiExecutable ./apps/astrodeck-gpui/target/release/astrodeck-gpui.exe `
  -WarmupSeconds 10 -Seconds 60 `
  -OutputPath ./artifacts/performance-comparison.html
```

It reports average and peak CPU, GPU, and resident memory for each process tree,
plus GPUI minus Tauri deltas. GPU values come from Windows GPU engine counters
and show as unavailable when the driver does not expose them. Capture both apps
with the same display, window size, page, data, and idle/playback state before
using the numbers as a migration comparison. No comparable baseline is recorded
yet because GPUI still lacks several Tauri screens and visuals.
