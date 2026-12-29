<p align="center">
  <img src="src/assets/app-icon.png" alt="AstroDeck" width="256" />
</p>

# AstroDeck

<p>
  <a href="https://www.buymeacoffee.com/wolfskii">
    <img src="https://img.buymeacoffee.com/button-api/?text=Buy%20me%20a%20coffee&emoji=&slug=wolfskii&button_colour=FFDD00&font_colour=000000&font_family=Cookie&outline_colour=000000&coffee_colour=ffffff" alt="Buy me a coffee" />
  </a>
</p>

Your other screen, ready for anything. AstroDeck is a free, modern dashboard for time, music, and everyday apps, with built-in Spotify and YouTube Music support. Use a mouse or control it with your touchscreen. No extra hardware required.

## Apps

Open an app from the bar on the left. **Settings → Apps** turns any of them on or off. Settings itself stays in the bar.

| App | What you get |
| --- | --- |
| Home | Clock, today's date, local weather, and the track that is playing, with previous, play/pause, and next |
| Spotify | Now playing, playlists, a reorderable queue, likes, shuffle, volume, and seek. After a restart, play or next carries on from the last playlist, album, or artist, including one last played in the Spotify apps |
| YouTube | YouTube Music search and playback, saved songs, and local playlists |
| System media | Whatever the computer is already playing |
| Performance | CPU, memory, graphics, network, and storage |
| Teams | Meeting controls: reactions, mute, camera, share, raise hand, chat, and leave |
| VS Code | A workspace page aimed at VS Code and Cursor |
| Weather | A forecast for the same place shown on Home |
| Websites | Any site you add in Settings. It fills the window, with the sidebar still on top |

Some websites refuse to be shown inside another app and stay blank.

## Connections

| Connection | How it works |
| --- | --- |
| Spotify | Sign in from **Settings → Spotify**. The built-in sign-in plays through AstroDeck and needs Spotify Premium. A developer Client ID uses Spotify's Web API for likes, shuffle, and device volume. |
| YouTube Music | No Google sign-in. Playback uses a guest profile stored on this computer. Lyrics can fall back through LRCLIB, Musixmatch, Kugou, and NetEase, in the order you set. |
| System media | Reads the computer's now-playing session and controls play, skip, seek, and output volume. |
| Microsoft Teams | **Settings → Microsoft Teams** turns on the local Teams device API for reactions, chat, and meeting state. Mute, camera, share, raise hand, and leave use Teams keyboard shortcuts. Restart Teams after setup. |
| Weather | Home and the Weather app use [Open-Meteo](https://open-meteo.com/) for the computer's location, or a place you set under **Settings → Home**. |

The window can sit in the system tray. Closing it hides AstroDeck instead of quitting. From **Settings → General** you can start with the computer, start in the tray, or hide the Windows taskbar button while the window is open.

## Features

- **Sidebar** — Home, music, Teams, weather, websites you add, and Settings
- **Touch or mouse** — Large controls. Touch is optional
- **Plugin system** — Extra apps can still be added as JSON plugins
- **Windows, macOS, and Linux**

## Tech Stack

- **Native desktop app:** GPUI and Rust
- **Legacy desktop app:** Tauri 2, Svelte 5, TypeScript, and Vite
- **System info:** sysinfo

## Quick Start

### Prerequisites

- Node.js 18+
- Rust toolchain
- Cargo Packager: `cargo install cargo-packager --locked --version 0.11.8`

### Setup

```bash
git clone https://github.com/Wolfskii/AstroDeck.git
cd AstroDeck
npm install
cargo run --manifest-path apps/astrodeck-gpui/Cargo.toml
```

Or using Taskfile (after copying `.env.example` to `.env`):

```bash
task install && task dev
```

`task dev` and the default package commands run the native GPUI app. The legacy
Tauri frontend remains available with `task tauri:dev` while cross-platform
feature parity and release verification continue.

## Releases (GitHub Actions)

Pushes and merges to **`develop`** and **`production`** trigger the [Release workflow](.github/workflows/release.yml).

| Branch | Version bump | GitHub release |
| --- | --- | --- |
| `develop` | Patch (`0.1.0` → `0.1.1`) | Pre-release (`v0.1.1-dev`) |
| `production` | Minor, patch reset (`0.1.x` → `0.2.0`) | Stable release (`v0.2.0`) |

Each run builds **Windows** and **Linux** artifacts (installers + portable builds) and attaches them to the release with sorted commit notes. The macOS build is turned off for now; it is commented out in the workflows.

### Version file

The canonical version lives in [`VERSION`](VERSION) (currently `0.1.0`). CI syncs it into `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, and `apps/astrodeck-gpui/Cargo.toml`.

To **pin a specific version**, edit `VERSION` and commit it with your changes. If that commit changes `VERSION` to something other than the auto-bump result, the pipeline uses your value instead.

After a successful release, the workflow commits the resolved version back to the branch with `[skip ci]`.

## Packaging

AstroDeck can also build native production packages locally through the Taskfile or npm scripts.

### Default Host Build

Build for the current OS:

```bash
task deploy
```

This runs `scripts/package-gpui.mjs`. Local packaging bumps the patch version
with a numeric prerelease (for example `0.1.3` → `0.1.4-1`) before building,
so each local installer shows a distinct version in Settings → Updates. CI
releases keep the GitHub versioning rules below. Use `task deploy:tauri` to
package the legacy Tauri app.

It builds the GPUI release binary, packages it for the current host OS, and
copies the resulting installer into:

```text
.artifacts/<platform>/
```

The original GPUI package output also remains in:

```text
apps/astrodeck-gpui/target/release/
```

### Explicit Platform Tasks

```bash
task deploy:windows
task deploy:macos
task deploy:linux
```

Equivalent npm commands:

```bash
npm run package:app
npm run package:windows
npm run package:macos
npm run package:linux
```

### Platform Notes

- `task deploy` is the recommended default because it targets the current host OS automatically.
- Windows packaging works on Windows and produces native installers such as `.msi` and `.exe`.
- GPUI packages must be built on their target host OS. CI builds Windows and Linux packages on native runners.
- The legacy Tauri package command retains its Docker-assisted Linux build path.

### Cross-Building From Windows

- `task deploy:linux` on Windows: use a Linux host or the native Linux CI runner.
- `task deploy:macos` on Windows: use a macOS host (the macOS CI build is turned off for now).

## Project Structure

```
AstroDeck/
├── src/              # Svelte frontend (sidebar, Home, music, settings)
├── src-tauri/        # Rust backend (Spotify, YouTube Music, media, Teams, weather)
├── apps/astrodeck-gpui/ # Native GPUI desktop app
├── plugins/          # Built-in plugin folders and manifests
├── scripts/          # Packaging and helper scripts
├── docs/             # Documentation
└── ...
```

## Adding Plugins

Built-in apps live in `plugins/` as folders with a `plugin.json`:

- `clock` — Home
- `spotify`
- `youtubeMusic`
- `media` — system media
- `teams`
- `vscode`

A plugin folder needs:

- `id` — unique id, also the sidebar scene id
- `name` — display name
- `priority` — used when more than one app is detected
- `triggers` — optional process or window rules
- `view` — optional screen, such as `mediaPlayer`
- `layout` — button grid used when the app has no dedicated screen

User plugins in `~/AstroDeck/plugins/` override a built-in with the same `id`. See [Plugins](docs/plugins.md).

## Documentation

- [Architecture](docs/architecture.md)
- [Detectors](docs/detectors.md)
- [Layouts](docs/layouts.md)
- [Plugins](docs/plugins.md)
- [Actions](docs/actions.md)
- [Roadmap](docs/roadmap.md)

## License

MIT
