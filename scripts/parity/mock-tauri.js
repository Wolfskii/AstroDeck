// Runs in the page before the Svelte app: a fake Tauri backend that serves fixtures.
// `window.__PARITY__` is set by capture-tauri.mjs.
(() => {
  const { fixtures: fx, covers, scene } = window.__PARITY__;
  const prefs = { ...fx.preferences, ...(window.__PARITY__.preferences ?? {}) };
  const listeners = new Map();
  let nextId = 1;
  const callbacks = new Map();
  const cover = (track, name) => ({ ...track, coverArtUrl: covers[name] });
  const ring = ["a", "b", "c"];
  const sceneLayouts = window.__PARITY__.plugins;
  let sceneId = scene;

  const sceneState = () => ({
    activeSceneId: sceneId,
    layout: sceneLayouts.find((plugin) => plugin.id === sceneId)?.layout ?? null,
    availableScenes: sceneLayouts.map((plugin) => plugin.id),
  });
  const emit = (event, payload) => {
    for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, id, payload });
  };
  window.__PARITY_EMIT__ = emit;

  const nowMs = Date.now();
  const report = (value) => ({
    ...value,
    windows: value.windows.map(({ resetsInMinutes, ...rest }) => ({
      ...rest,
      resetsAt: new Date(nowMs + resetsInMinutes * 60_000).toISOString(),
    })),
  });
  const clock = () => ({
    temperatureUnit: prefs.temperature_unit,
    location: prefs.clock_location,
    digitColor: prefs.clock_digit_color,
    digitBorder: prefs.clock_digit_border,
    digitBorderColor: prefs.clock_digit_border_color,
    digitBorderWidth: prefs.clock_digit_border_width,
    bgColorCustom: prefs.clock_bg_color_custom,
    bgColor: prefs.clock_bg_color,
    weatherCard: prefs.clock_weather_card,
    weatherCardColor: prefs.clock_weather_card_color,
  });

  const commands = {
    get_active_scene: sceneState,
    set_active_scene: ({ sceneId: id }) => {
      sceneId = id;
      emit("scene-changed", sceneState());
    },
    get_plugins: () => sceneLayouts,
    log_to_bus: () => null,
    get_os_now_playing: () =>
      window.__PARITY__.noMedia ? null : { ...fx.media, coverArtUrl: covers.media, ...(window.__PARITY__.media ?? {}) },
    get_output_volume: () => fx.outputVolume,
    get_teams_setup_status: () => fx.teamsSetup,
    get_teams_status: () => fx.teams,
    get_spotify_status: () =>
      window.__PARITY__.noSpotify
        ? { isConfigured: true, isAuthenticated: false, hasActiveDevice: false, playbackState: "stopped", isPlaying: false, message: "Connect Spotify in Settings" }
        : { ...fx.spotify, currentCoverArtUrl: covers.spotify, ...(window.__PARITY__.spotify ?? {}) },
    get_spotify_client_config: () => ({ authMode: window.__PARITY__.authMode ?? "official", clientId: "", lockedByEnv: false }),
    list_spotify_playlists: () => ({
      ...fx.spotifyPlaylists,
      items: fx.spotifyPlaylists.items.map((item, i) => ({ ...item, imageUrl: covers[ring[i % 3]] })),
    }),
    get_pinned_playlists: () => prefs.pinned_playlists,
    get_spotify_queue: () => ({
      ...fx.spotifyQueue,
      current: cover(fx.spotifyQueue.current, "spotify"),
      upNext: fx.spotifyQueue.upNext.map((item, i) => cover(item, ring[i % 3])),
    }),
    list_spotify_add_playlists: () =>
      fx.spotifyAddPlaylists.map((item, i) => ({ ...item, imageUrl: covers[ring[i % 3]] })),
    get_spotify_lyrics: () => fx.lyrics,
    get_lyrics: () => fx.lyrics,
    get_youtube_music_status: () =>
      window.__PARITY__.noYouTube
        ? { ...fx.youtube, currentTrackName: null, currentArtistName: null, currentAlbumName: null, currentItemId: null, playbackState: "stopped" }
        : { ...fx.youtube, currentCoverArtUrl: covers.youtube },
    get_youtube_music_library: () => ({
      ...fx.youtubeLibrary,
      savedTracks: fx.youtubeLibrary.savedTracks.map((item, i) => cover(item, ring[i % 3])),
    }),
    search_youtube_music: () => fx.youtubeResults.map((item, i) => cover(item, ring[i % 3])),
    discover_youtube_music: () => fx.youtubeResults.map((item, i) => cover(item, ring[i % 3])),
    get_system_stats: () => fx.system,
    start_speed_test: ({ id }) => {
      emit("speed-test-progress", { ...fx.speedTest, id });
      return null;
    },
    get_ai_sessions: () => ({
      ...fx.aiSessions,
      nowMs,
      claudeSessions: fx.aiSessions.claudeSessions.map(({ agoMs, startedAgoMs, ...rest }) => ({
        ...rest,
        updatedAt: nowMs - agoMs,
        startedAt: nowMs - startedAgoMs,
      })),
    }),
    get_ai_usage: () => ({ ...fx.aiUsage, claude: report(fx.aiUsage.claude), copilot: report(fx.aiUsage.copilot) }),
    get_app_version: () => fx.update.currentVersion,
    check_for_app_update: () =>
      window.__PARITY__.update
        ? fx.update
        : { available: false, currentVersion: fx.update.currentVersion, latestVersion: null, releaseName: null, releaseNotes: null, releaseUrl: null, downloadUrl: null, installerName: null },
    get_update_popups_enabled: () => prefs.show_update_popups,
    get_skipped_update_version: () => null,
    get_start_minimized: () => prefs.start_minimized,
    get_hide_taskbar_icon: () => prefs.hide_taskbar_icon,
    get_custom_views: () => prefs.custom_views,
    get_disabled_apps: () => prefs.disabled_apps,
    get_start_fullscreen: () => prefs.start_fullscreen,
    get_scene_background: () => prefs.scene_background,
    get_show_settings_terminal: () => prefs.show_settings_terminal,
    get_controls_backdrop_enabled: () => prefs.controls_backdrop,
    get_controls_transparency: () => prefs.controls_transparency,
    get_controls_overlay_color: () => prefs.controls_overlay_color,
    get_controls_overlay_custom: () => prefs.controls_overlay_custom,
    get_audio_visualizer_enabled: () => prefs.audio_visualizer,
    get_audio_visualizer_status: () => ({ supported: true, enabled: prefs.audio_visualizer, running: false, error: null }),
    get_performance_frosted: () => prefs.performance_frosted,
    get_speed_test_provider: () => prefs.speed_test_provider,
    get_settings_theme: () => prefs.settings_theme,
    get_clock_settings: clock,
    set_clock_settings: clock,
    get_auto_switch_scenes: () => ({ spotify: true }),
    set_auto_switch_scene: () => ({ spotify: true }),
    "plugin:event|listen": ({ event, handler }) => {
      listeners.set(event, [...(listeners.get(event) ?? []), handler]);
      return handler;
    },
    "plugin:window|is_visible": () => true,
    "plugin:window|is_fullscreen": () => false,
    "plugin:autostart|is_enabled": () => false,
    "plugin:app|default_window_icon": () => null,
    "plugin:menu|new": () => [nextId++, "menu"],
    "plugin:tray|new": () => [nextId++, "tray"],
    "plugin:resources|close": () => null,
  };

  // The animated backgrounds run on a clock of their own: 50 ms per frame, and each stops drawing
  // after 160 frames, so every capture shows the same moment (8 seconds in).
  const STEPS = 160;
  let step = 0;
  const nextFrame = window.requestAnimationFrame.bind(window);
  performance.now = () => step * 50;
  window.requestAnimationFrame = (callback) => nextFrame(() => callback(step * 50));
  const tick = () => {
    step += 1;
    nextFrame(tick);
  };
  nextFrame(tick);
  const started = new Map();
  const getContext = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (kind, ...rest) {
    const context = getContext.call(this, kind, ...rest);
    if (context && kind.startsWith("webgl") && !started.has(context)) {
      started.set(context, step);
      for (const name of ["clear", "drawArrays", "drawElements", "drawArraysInstanced", "drawElementsInstanced"]) {
        const draw = context[name].bind(context);
        context[name] = (...values) => {
          if (step - started.get(context) <= STEPS) draw(...values);
        };
      }
    }
    return context;
  };
  window.__PARITY_SCENES_DONE__ = () => [...started].every(([, at]) => step - at > STEPS);

  window.__PARITY_UNKNOWN__ = [];
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback(callback) {
      const id = nextId++;
      callbacks.set(id, callback);
      return id;
    },
    unregisterCallback: (id) => callbacks.delete(id),
    convertFileSrc: (path) => path,
    invoke: async (command, args = {}) => {
      if (command in commands) return structuredClone(commands[command](args) ?? null);
      if (!command.startsWith("plugin:") && !command.startsWith("set_")) window.__PARITY_UNKNOWN__.push(command);
      return null;
    },
  };
})();
