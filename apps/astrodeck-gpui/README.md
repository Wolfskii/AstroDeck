# AstroDeck GPUI port

This is AstroDeck's native GPUI desktop app and the default for local development
and packaging. Its screens and behavior follow the Tauri app in `src/` and
`src-tauri/`, which stays in the repository as the reference. Both share the
preferences file and the crates in `crates/`.

Run it from the repository root:

```sh
cargo run --manifest-path apps/astrodeck-gpui/Cargo.toml
```

Pass `-- --show` to open the window even when the app is set to start in the tray.

## How it matches Tauri

- **Screens.** Home, Weather, Performance, AI status, the three players with
  their sheets, Teams, VS Code, external plugins, websites, every Settings
  section, the activity log, and the update question are laid out from the same
  measurements as the Svelte components.
- **Backgrounds.** A thread with its own offscreen OpenGL context runs the
  shaders of the Svelte app and hands finished frames to the interface.
- **Window.** The app lives in the tray, opens and closes with the detected
  apps, and remembers its place, size, and maximized or fullscreen state. On
  Windows a click does not take the focus from a game or another program; only a
  text field does, and leaving the field gives the focus back.
- **Players.** Buttons answer at once and fall back when a service refuses the
  change. Spotify's own app is followed through the system's media session, so a
  song change shows before Spotify's web API reports it. Music that AstroDeck plays
  itself moves along when another audio output becomes the system's default.
- **Websites.** Each opens in a web view inside the window and stays loaded for
  five minutes after leaving it.

## Only in this app

- **AI providers.** AI status shows Claude Code, Codex, GitHub Copilot and
  OpenCode; choose them under Settings → AI status. Sessions are read from the
  files these programs keep on the computer, and usage comes from their own
  services with the login that is already there. A new provider goes into
  `PROVIDERS` in `ai_status.rs`, with its sessions in `ai_sessions.rs`.
- **Notifications.** `Home::notify` slides a card in from the top of the window
  in front of every page, and a click on it opens the app it names. One shows at
  a time, for five seconds, and the next comes in once it is gone. So far
  `ai_watch.rs` uses it for finished tasks, questions and plan limits.

## Known differences

- YouTube Music search results are laid out differently from the Tauri sheet.
- The color picker of the website form opens in place instead of as a popup of
  the browser.
- The Apps section has no sideways scrollbar in a small window.
- The update question hides an open website, because a web view always sits on
  top of the native interface.
- Starting the app a second time brings up the window that already runs.
- Text is drawn by GPUI, so letter edges differ slightly and some positions are
  rounded to the next pixel.

## Platforms

Windows is the platform the port is checked on. On other systems:

- Linux uses MPRIS for system media. Wayland sessions with XWayland use GPUI's
  X11 backend so websites can be shown; without XWayland they show a message.
- macOS uses MediaRemote, which cannot seek and may be unavailable on macOS 15.4
  and later. Apple restricts access to that framework.
- Keeping the focus away, editor shortcuts, the audio visualizer, and the native
  location fallback are Windows only.

## Things to know when both apps are installed

- Do not use the same settings or music services in both at the same time. Their
  writes to the preferences, the guest library, and the Spotify data are not
  coordinated.
- Teams needs its own pairing for this app, because it keeps a separate token.
- The sign-in startup entry is separate from Tauri's. Debug builds cannot be
  added to startup.
- Both send activity to `ws://127.0.0.1:3211` (override with `WEBSOCKET_PORT`).
  If Tauri has the port, GPUI retries until it is free.
- The updater only offers an installer whose release asset name includes GPUI.
  Releases contain an MSI, a deb, and a DMG next to standalone binaries.

## Checking against Tauri

`scripts/parity/` photographs both apps on Windows with the same fixture data
and compares the pictures. The GPUI windows are cloaked, so nothing appears on
the desktop.

Debug builds also understand these variables, for running the whole app without
touching real data:

| Variable | Effect |
| --- | --- |
| `ASTRODECK_QUIET=1` | Keeps the window and the tray icon invisible |
| `ASTRODECK_GPUI_PREFERENCES=<file>` | Uses this preferences file, and its folder for the window state and the Spotify and YouTube Music data |
| `LOCALAPPDATA=<folder>` | Keeps the Teams pairing token in this folder |

## Windows resource comparison

The current Windows Home process-tree sample is recorded in the
[migration comparison](../../docs/gpui-migration-measurement.md). Both apps
showed the same paused track, clock, Overcast weather at 1°C, and transport
controls. Tauri animates its WebGL scene while GPUI gently pans and zooms a
cached software-rendered mesh texture; GPUI's image generation is outside this
steady-state sample.
The playback waveform was idle in this sample and redraws at 60 FPS while music
plays. The GPU reading is not a renderer-only comparison. The sampler
can launch release binaries separately or attach to two already-running apps
after placing them on the same page and workload:

```powershell
$tauriPid = (Get-Process astrodeck | Select-Object -First 1).Id
$gpuiPid = (Get-Process astrodeck-gpui | Select-Object -First 1).Id
./scripts/compare-desktop-performance.ps1 `
  -TauriExecutable ./src-tauri/target/release/astrodeck.exe `
  -GpuiExecutable ./apps/astrodeck-gpui/target/release/astrodeck-gpui.exe `
  -TauriProcessId $tauriPid -GpuiProcessId $gpuiPid `
  -WarmupSeconds 10 -Seconds 30 `
  -OutputPath ./artifacts/performance-home-comparison.html
```

It reports average and peak CPU, GPU, and resident memory for each process tree,
plus GPUI minus Tauri deltas. GPU values come from Windows GPU engine counters
and show as unavailable when the driver does not expose them. See
`../../docs/performance-provisional.md` for current measured values and limits.
