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
  ...settings("dark"),
  ...settings("light"),
];

export const SIZES = [
  { name: "wide", width: 1280, height: 800 },
  { name: "default", width: 800, height: 600 },
];
