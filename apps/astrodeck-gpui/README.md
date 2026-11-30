# AstroDeck GPUI port

This is AstroDeck's native GPUI desktop app and the default for local development
and packaging. Feature parity with the legacy Tauri build is still in progress.
It currently shows a
clock, a basic weather forecast, system media controls on
Windows, macOS, and Linux, a VS Code / Cursor shortcut page, and a system statistics view. Its
partial Settings page changes tray startup, Windows sign-in startup,
fullscreen and taskbar options, temperature units, clock color presets and
custom hex colors, settings themes, and visibility of the available apps. F11
toggles fullscreen and Escape exits it.
It supports clock digit outlines, custom clock colors and backgrounds, and a
custom Home weather-card color. The outline color and width are adjustable in
Settings. On Windows
it can start in the tray, reopen on left-click, and
hide there when the window is closed. It loads external grid plugins from
`~/AstroDeck/plugins` at startup and can execute declarative open and launch
actions, plus Teams, Spotify, YouTube Music, system media, core, and VS Code
namespace actions. It also displays raster or SVG button images. External grid plugins
reload every three seconds. Automatic scene switching evaluates the shared
plugin process and window-title triggers every two seconds, selects the highest
priority match, and can be enabled per scene in Settings. Teams, Spotify, local
system media, VS Code, and external grid scenes are supported. System media currently
supports title, artist, artwork, previous/play/next, seek and volume sliders, and
timed seek controls on Windows. Linux uses MPRIS for metadata, artwork, transport,
seeking and per-player volume where the player exposes it. macOS system media
uses the same MediaRemote transport and output-volume integration as Tauri; that
platform does not support seek commands. MediaRemote access may be unavailable on
macOS 15.4 and later because Apple enforces an entitlement on the private framework.
YouTube Music has a native full-window player with large cover art, track
metadata, transport, seek and volume sliders, shuffle, saved-track controls,
playlist actions, search results, and the Trending, Most popular, Popular
playlists, and Chill playlists discovery categories. It also searches LRCLIB,
Musixmatch, Kugou, and NetEase for synced lyrics in that order; the provider
order can be changed in Settings. Its discovery controls are inline rather than
the Tauri search sheet, and the remaining details still need
visual comparison. The Spotify page now uses a full-window player layout with
large cover art, track metadata, transport and seek controls, volume, queue,
playlists, lyrics, and saved-track actions. When Spotify is not connected in
GPUI, it can show the current system media session and use its transport.
Playlist browsing uses cover-art cards with pinning and background image loading
that does not block playback commands. A live account's saved Spotify session,
track metadata, and artwork were verified in the GPUI player; transport actions
were not exercised in that visual check. Spotify Settings can choose official or
custom client authentication and save a developer Client ID.
Weather uses the existing GeoJS and Open-Meteo providers. Home settings can
search for a place and choose a result, or return to device location. When the
GeoJS lookup fails, Windows GPUI asks Windows Location Services for a position;
macOS and Linux do not yet have a native location fallback. Home now uses Tauri's responsive clock
scale and date placement, plus the condition, large temperature, and location
hierarchy in its dark translucent weather card. Home and forecast reuse Tauri's
Meteocons weather glyphs, and the Home card follows Tauri's spacing and scale.
The forecast
view separates current conditions and each forecast day into cards. Scene
backgrounds can be selected from Settings. The Home mesh preset software-renders
Tauri's shader composition, luminance compression, and grain into a cached
texture, then applies a subtle 30 FPS pan and zoom. It avoids rerunning the
software shader each frame, though the moving texture is still an approximation
of Tauri's animated WebGL mesh. Other presets use
native gradients, cached color fields, and a lightweight starfield for Cosmos
and Aurora; Spotify and YouTube Music backgrounds are tinted from current cover
art. The Home mesh uses album colors while music is playing, and the neutral
accent hue refreshes every 18 seconds. These renderers still differ from
Tauri's continuously animated WebGL effects.
Media settings include a control backdrop toggle, transparency slider, black,
navy, or plum overlay presets, and a custom `#RRGGBB` tint for GPUI playback
control surfaces.
The AI status page reads active Claude Code sessions and Claude/Copilot usage.
Copilot usage needs an optional GitHub token saved in Settings. The Performance
page includes Cloudflare, Fast.com, and Bredbandskollen speed tests with live
progress. An optional Windows loopback audio visualizer adds audio reactive bars
to Home and captures audio only while Home is open.

Custom websites can be added, shown or hidden in the sidebar, and opened in a
child WebView inside the GPUI window on Windows, macOS, and Linux. Linux
initializes WebKitGTK and pumps its event loop alongside GPUI. Wayland sessions
with XWayland use GPUI's X11 backend so GTK WebViews can attach to the same
window; Wayland sessions without XWayland show a platform-specific unsupported
message because Wry's GTK-container path cannot attach to GPUI's native
Wayland surface. GPUI settings support names,
addresses, accent colors, and a smaller set of sidebar icons. Release checks use
GitHub and can run at startup. The updater ignores Tauri installer assets and
only offers an installer whose release asset name includes GPUI. The release
workflow packages an MSI, deb, and DMG for the native app in addition to its
standalone binaries.

Settings writes preserve unrelated JSON fields, including the per-scene switch
preferences. Simultaneous preference, guest-library, and Spotify data writes
from GPUI and Tauri are not coordinated.
Avoid using the same settings or music services in both at the same time. The
native Settings page now uses a section sidebar and includes YouTube guest
profile status and configurable lyrics-provider order. Its optional Settings
terminal records native navigation, media, Teams, plugin, shortcut, and
preference activity, with copy and clear controls. GPUI broadcasts structured
activity entries to WebSocket clients at `ws://127.0.0.1:3211` (override with
`WEBSOCKET_PORT`). If Tauri already owns that port, GPUI retries until it is
available. The GPUI startup entry is separate from Tauri's on Windows,
macOS, and Linux; enabling or disabling it does not change the Tauri entry.
Debug builds cannot be added to startup.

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
repository root. Pass `-- --show` to open a window even when startup is set to
minimize to the tray. Release builds attach AstroDeck GPUI installers for
Windows (MSI), Linux (deb), and macOS (DMG), alongside standalone binaries.
Release builds now publish only GPUI desktop artifacts. The GPUI updater selects
the GPUI-named installer.
Several shader effects, appearance and integration settings, and other visual
and interaction details still differ from Tauri.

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
