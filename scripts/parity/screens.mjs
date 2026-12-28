// Every screen both apps are compared on. `nav` is the side-nav entry, `section` a Settings
// section, and `click` the aria-labels or selectors that open a sheet in the Svelte app.
export const SETTINGS_SECTIONS = [
  "general", "appearance", "performance", "aiStatus", "clock", "customViews",
  "updates", "spotify", "youtubeMusic", "teams",
];

const settings = (theme) =>
  SETTINGS_SECTIONS.map((section) => ({
    id: `settings-${section}${theme === "dark" ? "" : `-${theme}`}`,
    nav: "Settings",
    section,
    preferences: { settings_theme: theme },
  }));

const SCENES = [
  "mesh-gradient", "dithering", "neuro-noise", "grain-gradient", "metaballs", "pulsing-border", "fluted-glass",
  "water", "liquid-gradient", "aurora", "cosmos", "warp", "prism", "horizon", "spectrum", "bokeh", "ripple",
  "helix", "plasma", "kaleido", "silk", "vortex", "mosaic", "rain", "embers", "lattice",
];

const SKIES = [["clear", 0], ["night", 0, 0], ["partly", 2], ["partly-night", 2, 0], ["fog", 45], ["rain", 61], ["snow", 71], ["thunder", 95]];

// The forecast a screen shows.
export const forecast = (fixtures, screen) =>
  ({ ...fixtures.forecast, current: { ...fixtures.forecast.current, ...screen.weather } });

export const SCREENS = [
  { id: "home", nav: "Home" },
  { id: "home-idle", nav: "Home", noMedia: true, noSpotify: true, noYouTube: true },
  { id: "home-plain", nav: "Home", preferences: { scene_background: "off", clock_weather_card: false } },
  { id: "home-outline", nav: "Home", preferences: { clock_digit_border: true, clock_digit_border_color: "#ffffff" } },
  { id: "spotify", nav: "Spotify" },
  { id: "spotify-disconnected", nav: "Spotify", noSpotify: true },
  { id: "spotify-queue", nav: "Spotify", click: ['[aria-label="Show the queue"]'] },
  { id: "spotify-playlists", nav: "Spotify", click: ['[aria-label="Browse playlists"]'] },
  { id: "spotify-add", nav: "Spotify", click: ['.car-controls-row > button:first-child'] },
  { id: "spotify-lyrics", nav: "Spotify", click: ['[aria-label="Show lyrics"]'] },
  { id: "spotify-volume", nav: "Spotify", click: [".car-volume-btn"] },
  { id: "spotify-off", nav: "Spotify", preferences: { scene_background: "off" } },
  { id: "spotify-pulsing", nav: "Spotify", preferences: { scene_background: "pulsing-border" } },
  { id: "youtube", nav: "YouTube" },
  { id: "youtube-empty", nav: "YouTube", noYouTube: true },
  { id: "youtube-explore", nav: "YouTube", click: ['[aria-label="Search YouTube Music"]'] },
  { id: "youtube-results", nav: "YouTube", click: ['[aria-label="Search YouTube Music"]', ".youtube-discovery-trigger", ".youtube-discovery-menu button:first-child"] },
  { id: "youtube-library", nav: "YouTube", click: ['[aria-label="Saved YouTube Music"]'] },
  { id: "youtube-add", nav: "YouTube", click: ['.car-controls-row > button:first-child'] },
  { id: "media", nav: "System media" },
  { id: "media-empty", nav: "System media", noMedia: true },
  { id: "performance", nav: "Performance" },
  { id: "performance-speed", nav: "Performance", preferences: { speed_test_provider: "fast" }, click: [".speed-btn"] },
  { id: "performance-solid", nav: "Performance", preferences: { performance_frosted: false } },
  { id: "ai-status", nav: "AI status" },
  { id: "teams", nav: "Teams" },
  { id: "vscode", nav: "VS Code" },
  { id: "teams-off", nav: "Teams", preferences: { scene_background: "off" } },
  { id: "vscode-off", nav: "VS Code", preferences: { scene_background: "off" } },
  { id: "plugin", scene: "demo" },
  { id: "weather", nav: "Weather" },
  ...SKIES.map(([id, code, day = 1]) => ({ id: `weather-${id}`, nav: "Weather", weather: { weather_code: code, is_day: day } })),
  { id: "update-popup", nav: "Home", update: true },
  { id: "settings-terminal", nav: "Settings", section: "general", preferences: { show_settings_terminal: true } },
  ...SCENES.map((style) => ({ id: `scene-${style}`, nav: "System media", preferences: { scene_background: style } })),
  // Parts of Settings that need a scroll or a click. `scroll` is a distance or "end".
  { id: "settings-appearance-end", nav: "Settings", section: "appearance", scroll: "end", preferences: { controls_overlay_custom: true, controls_overlay_color: "#7b2d8e" } },
  { id: "settings-appearance-picker", nav: "Settings", section: "appearance", scroll: "end", click: [".spectrum-swatch"], preferences: { controls_overlay_custom: true, controls_overlay_color: "#7b2d8e", settings_theme: "light" } },
  { id: "settings-clock-middle", nav: "Settings", section: "clock", scroll: 520, preferences: { clock_digit_border: true, clock_digit_border_color: "#5ee0a0", clock_bg_color_custom: true } },
  { id: "settings-clock-end", nav: "Settings", section: "clock", scroll: "end", preferences: { clock_digit_border: true, clock_bg_color_custom: true, clock_location: "Stockholm, Sweden", settings_theme: "light" } },
  { id: "settings-customViews-form", nav: "Settings", section: "customViews", scroll: "end", click: [".add-row .btn"] },
  { id: "settings-customViews-edit", nav: "Settings", section: "customViews", scroll: 560, click: [".view-actions .btn:nth-child(2)"], preferences: { settings_theme: "light" } },
  { id: "settings-spotify-custom", nav: "Settings", section: "spotify", scroll: "end", authMode: "custom" },
  { id: "settings-spotify-connected", nav: "Settings", section: "spotify", scroll: "end", spotifyStatus: true, preferences: { settings_theme: "light" } },
  { id: "settings-updates-available", nav: "Settings", section: "updates", update: true },
  { id: "settings-updates-available-light", nav: "Settings", section: "updates", update: true, preferences: { settings_theme: "light" } },
  ...settings("dark"),
  ...settings("light"),
];

export const SIZES = [
  { name: "wide", width: 1280, height: 800 },
  { name: "default", width: 800, height: 600 },
];
