// Photographs the GPUI app with the same fixtures as capture-tauri.mjs. Nothing shows on screen.
//   node scripts/parity/capture-gpui.mjs [out dir] [--only id,id] [--size wide] [--no-build]
import { spawn, spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { forecast, SCREENS, SIZES } from "./screens.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");
const args = process.argv.slice(2);
const option = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : null);
const out = resolve(args[0] && !args[0].startsWith("--") ? args[0] : join(root, ".artifacts/parity/gpui"));
const only = option("--only")?.split(",");
const manifest = join(root, "apps/astrodeck-gpui/Cargo.toml");

const fx = JSON.parse(readFileSync(join(here, "fixtures.json"), "utf8"));
const coverDir = join(root, ".artifacts/parity/covers");
const covers = Object.fromEntries(readdirSync(coverDir).map((file) => [file.replace(".png", ""), join(coverDir, file)]));
const ring = [covers.a, covers.b, covers.c];
const nowMs = new Date(fx.now).getTime();
const track = (item, url) => ({ itemType: "track", ...item, coverArtUrl: url });
const report = (value) => ({
  ...value,
  windows: value.windows.map(({ resetsInMinutes, ...rest }) => ({
    ...rest,
    resetsAt: new Date(nowMs + resetsInMinutes * 60_000).toISOString(),
  })),
});
const teamsOff = Object.fromEntries(
  ["isConnected", "isInMeeting", "isMuted", "isVideoOn", "isHandRaised", "isRecordingOn", "isBackgroundBlurred",
    "isSharing", "hasUnreadMessages", "canToggleMute", "canToggleVideo", "canToggleHand", "canToggleBlur",
    "canLeave", "canReact", "canToggleShareTray", "canToggleChat", "canStopSharing", "canPair"].map((key) => [key, false])
);

const ACTIONS = {
  "spotify-queue": "queue", "spotify-playlists": "playlists", "spotify-add": "add", "spotify-lyrics": "lyrics",
  "spotify-volume": "volume", "settings-appearance-picker": "picker", "settings-customViews-form": "form", "settings-customViews-edit": "edit", "youtube-explore": "explore", "youtube-results": "explore", "youtube-library": "library", "youtube-add": "add",
};
const nothing = { currentTrackName: null, currentArtistName: null, currentAlbumName: null, currentItemId: null, playbackState: "stopped" };

// Screens the Tauri app does not have. They are only photographed when `--only` names them.
const aiSessions = [
  { provider: "codex", sessionId: "c", name: "Make the admin pages responsive", cwd: "C:\\Work\\apps\\admin", entrypoint: "vscode", status: "busy", agoMs: 2000 },
  { provider: "codex", sessionId: "d", name: "Update the server", cwd: "C:\\Work\\server", entrypoint: "cli", status: "stopped", agoMs: 5400000 },
  { provider: "copilot", sessionId: "e", name: "Continue with the plan", cwd: "C:\\Work\\apps\\portal", entrypoint: "vscode", status: "waiting", agoMs: 60000 },
  { provider: "opencode", sessionId: "f", name: "Try another model", cwd: "C:\\Work\\tools", entrypoint: "cli", status: "idle", agoMs: 240000 },
];
const codexUsage = { plan: "plus", error: null, windows: [
  { label: "5-hour session", percentUsed: 100, detail: null, resetsInMinutes: 63 },
  { label: "Weekly", percentUsed: 29, detail: null, resetsInMinutes: 7000 },
] };
const notices = [
  { provider: "copilot", title: "Copilot needs your answer", text: "Continue with the plan" },
  { provider: "codex", title: "Codex limit reached", text: "5-hour session used up · Resets in 1h 3m" },
  { provider: "claude", title: "Claude is done", text: "12 min · Fix the login flow and write tests for every way it can fail" },
];
const everyone = { ai_providers: ["claude", "codex", "copilot", "opencode"] };
const EXTRA = [
  { id: "ai-three", nav: "AI status", aiSessions, codexUsage, preferences: { ai_providers: ["claude", "codex", "copilot"] } },
  { id: "ai-all", nav: "AI status", aiSessions, codexUsage, preferences: everyone },
  { id: "ai-one", nav: "AI status", aiSessions, codexUsage, preferences: { ai_providers: ["codex"] } },
  { id: "ai-none", nav: "AI status", preferences: { ai_providers: [] } },
  { id: "notice", nav: "Home", notices: notices.slice(2) },
  { id: "notices", nav: "Spotify", notices },
  { id: "notice-settings", nav: "Settings", section: "aiStatus", notices: notices.slice(1, 2), preferences: { settings_theme: "light" } },
  { id: "settings-ai-end", nav: "Settings", section: "aiStatus", scroll: "end", preferences: { settings_theme: "dark" } },
];

const screens = [...SCREENS, ...EXTRA.filter((screen) => only?.includes(screen.id))].filter((screen) => !only || only.includes(screen.id)).map((screen) => ({
  id: screen.id,
  page: screen.nav ?? "Plugin",
  section: screen.section ?? null,
  scroll: screen.scroll === "end" ? 1e6 : screen.scroll ?? 0,
  action: ACTIONS[screen.id] ?? null,
  now: fx.now,
  hue: fx.homeHue,
  city: fx.geo.city,
  country: fx.geo.country,
  data: {
    covers: Object.values(covers),
    preferences: { ...fx.preferences, ai_providers: ["claude", "copilot"], ...screen.preferences },
    media: screen.noMedia ? null : { ...fx.media, volume: fx.outputVolume, coverArtUrl: covers.media },
    // Without a song in YouTube Music, the web app has not asked for Spotify yet.
    // Settings show the status Spotify sends, and at first there is none.
    spotify: screen.noYouTube || (screen.nav === "Settings" && !screen.spotifyStatus) ? null : screen.noSpotify
      ? { ...fx.spotify, ...nothing, isAuthenticated: false, hasActiveDevice: false, progressMs: null, durationMs: null, isShuffle: false, isCurrentTrackSaved: false, currentTrackInOwnedPlaylist: false, message: "Connect Spotify in Settings" }
      : { ...fx.spotify, currentCoverArtUrl: covers.spotify },
    spotifyClientConfig: { authMode: screen.authMode ?? "official", clientId: "", lockedByEnv: false },
    spotifyQueue: {
      ...fx.spotifyQueue,
      current: track(fx.spotifyQueue.current, covers.spotify),
      upNext: fx.spotifyQueue.upNext.map((item, i) => track(item, ring[i % 3])),
    },
    spotifyPlaylists: { ...fx.spotifyPlaylists, items: fx.spotifyPlaylists.items.map((item, i) => ({ ...item, imageUrl: ring[i % 3] })) },
    spotifyAddPlaylists: fx.spotifyAddPlaylists.map((item, i) => ({ ...item, imageUrl: ring[i % 3] })),
    lyrics: fx.lyrics,
    youtube: screen.noYouTube ? { ...fx.youtube, ...nothing } : { ...fx.youtube, currentCoverArtUrl: covers.youtube },
    youtubeLibrary: { ...fx.youtubeLibrary, savedTracks: fx.youtubeLibrary.savedTracks.map((item, i) => ({ ...item, coverArtUrl: ring[i % 3] })) },
    youtubeResults: screen.id === "youtube-results" ? fx.youtubeResults.map((item, i) => ({ ...item, coverArtUrl: ring[i % 3] })) : [],
    plugins: [fx.demoPlugin],
    forecast: forecast(fx, screen),
    system: fx.system,
    publicIp: fx.publicIp,
    speedTest: screen.id === "performance-speed" ? { id: "", ...fx.speedTest } : null,
    aiSessions: {
      ...fx.aiSessions,
      sessions: [...fx.aiSessions.claudeSessions, ...(screen.aiSessions ?? [])].map(({ agoMs, name, ...rest }) => ({
        provider: "claude", ...rest, name: name || rest.cwd.split("\\").pop(), updatedAt: nowMs - agoMs,
      })),
    },
    aiUsage: {
      reports: { claude: report(fx.aiUsage.claude), copilot: report(fx.aiUsage.copilot), codex: report(screen.codexUsage ?? { plan: null, error: null, windows: [] }) },
      copilotTokenSaved: fx.aiUsage.copilotTokenSaved,
    },
    notices: screen.notices ?? [],
    teams: { ...teamsOff, ...fx.teams },
    teamsSetup: fx.teamsSetup,
    update: screen.update ? fx.update : null,
  },
}));

mkdirSync(out, { recursive: true });
const sizes = SIZES.filter((size) => !option("--size") || size.name === option("--size"));

if (!args.includes("--no-build")) {
  const built = spawnSync("cargo", ["build", "--quiet", "--manifest-path", manifest], { stdio: ["ignore", "inherit", "pipe"], encoding: "utf8" });
  if (built.status !== 0) {
    console.error(built.stderr);
    process.exit(built.status ?? 1);
  }
}
const exe = join(process.env.CARGO_TARGET_DIR ?? join(root, "apps/astrodeck-gpui/target"), "debug/astrodeck-gpui.exe");
// Screens are photographed one after the other, so several hidden copies share the work.
const jobs = Math.min(Number(option("--jobs") ?? 4), Math.ceil(screens.length / 4));
const runs = Array.from({ length: jobs }, (_, job) => {
  const plan = join(out, `plan-${job}.json`);
  const share = screens.filter((_, index) => index % jobs === job);
  writeFileSync(plan, JSON.stringify({ out, settleMs: Number(option("--settle") ?? 1200), sizes, screens: share }));
  const run = spawn(exe, [], {
    stdio: "inherit",
    windowsHide: true,
    timeout: 180_000,
    env: { ...process.env, ASTRODECK_PARITY: plan, ASTRODECK_GPUI_PREFERENCES: join(out, `preferences-${job}.json`) },
  });
  return new Promise((done) => {
    run.on("error", (error) => {
      console.error(error.message);
      done(1);
    });
    run.on("exit", (code) => done(code ?? 1));
  });
});
process.exit(Math.max(0, ...(await Promise.all(runs))));
