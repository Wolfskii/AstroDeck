# AstroDeck Architecture

## Overview

AstroDeck is a free, modern dashboard for your other screen: time, music, and everyday apps, with built-in Spotify and YouTube Music support. Use a mouse or a touchscreen. The default local desktop app is the native **GPUI** application in `apps/astrodeck-gpui`. The **Tauri 2** and **Svelte 5** implementation remains available as a legacy build while feature parity and release verification continue.

The window is one full-screen dashboard. A left sidebar switches apps: Home, Spotify, YouTube Music, system media, Teams, VS Code, Weather, Performance, AI status (what Claude Code, Codex, GitHub Copilot and OpenCode are doing, and plan usage; the Tauri app only shows Claude and Copilot), websites added in Settings, and Settings. Backgrounds draw behind that bar. Each app can be hidden from **Settings → Apps**.

## High-Level System Architecture

```mermaid
flowchart LR
  builtinPlugins[BuiltInPluginDirs]
  externalPlugins[ExternalUserPluginDirs]
  pluginLoader[PluginLoader]
  pluginRegistry[PluginRegistry]
  detectionLoop[DetectionLoop]
  modeEngine[ModeEngine]
  templateRenderer[TemplateRenderer]
  actionRuntime[ActionRuntime]
  osAdapters[OSAndApiAdapters]
  ui[UI]

  builtinPlugins --> pluginLoader
  externalPlugins --> pluginLoader
  pluginLoader --> pluginRegistry
  pluginRegistry --> detectionLoop
  detectionLoop --> modeEngine
  pluginRegistry --> templateRenderer
  modeEngine --> templateRenderer
  templateRenderer --> ui
  pluginRegistry --> actionRuntime
  actionRuntime --> osAdapters
```

## Data Flow

1. The plugin engine loads built-in plugin folders and external user plugin folders.
2. Plugin-local assets are normalized and declarative `actionSpec` buttons are registered.
3. The detector loop builds a detection context from process names, executable names, and visible window titles.
4. The mode engine resolves the active scene by trigger match and priority.
5. The frontend shows the selected app: Home, a media player, Teams, VS Code, Weather, a website embed, or a generic button grid.
6. Button clicks route to either legacy string handlers or declarative plugin runtime actions.
7. A background detector can still change the scene when Teams, Spotify, VS Code, or a local media session is detected. Apps turned off in Settings are skipped.

## Directory Structure

| Path | Description |
|------|-------------|
| `src/` | Frontend: Svelte 5, Vite, TypeScript |
| `src-tauri/` | Backend: Rust, Tauri 2 |
| `apps/astrodeck-gpui/` | Native GPUI desktop app and platform adapters |
| `plugins/` | Built-in plugin folders and legacy flat manifests |
| `~/AstroDeck/plugins/` | External user plugin folders loaded at runtime |

## Legacy Frontend Stack

- **Svelte 5** with runes (`$props`, `$state`, `$derived`)
- **Vite** for build and dev server
- **TypeScript** for type safety
- Components: `SideNav`, `HomeView`, `MediaPlayerView`, `TeamsScene`, `VsCodeScene`, `WeatherView`, `EmbedView`, `SettingsPanel`

## Legacy Tauri Backend Stack

- **Rust** with Tauri 2
- **sysinfo** for cross-platform process detection
- **serde** for JSON (de)serialization
- Modules: `spotify`, `youtube_music`, `os_media`, `teams_api`, `weather` (via the frontend Open-Meteo client), `detectors`, `mode_engine`, `layout_engine`, `plugin_engine`, `actions`

## GPUI Desktop App

The GPUI application is the default for local development and packaging. It
uses native Rust views and keeps shared configuration and product data in the
existing user data locations. The Tauri frontend remains an explicit legacy
build during the migration; its shader rendering and several platform-specific
integrations are not yet fully matched.

## State Management

- **AppState** (Rust): `Mutex`-wrapped `plugins`, `plugin_actions`, and `active_scene_id`
- **Frontend sync**: Tauri `scene-changed` event carries `SceneResponse` (active scene, layout, available scenes)
- Frontend subscribes via `app.listen()` and updates local state

## Plugins

- Plugin folders can contain `plugin.json` plus local assets
- Legacy flat JSON manifests are still accepted
- External plugins override built-ins on `id` collisions
- Each plugin defines: id, name, priority, triggers, layout, and optional `view` template metadata

## Browser Debug Panel

- `src-tauri/src/websocket.rs` exposes the log bus to the browser debug/settings panel
- It now also serves live plugin metadata in addition to logs and Spotify state
