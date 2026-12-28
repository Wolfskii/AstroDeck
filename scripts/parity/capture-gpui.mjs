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

const screens = SCREENS.filter((screen) => !only || only.includes(screen.id)).map((screen) => ({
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
    preferences: { ...fx.preferences, ...screen.preferences },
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
      nowMs,
      claudeSessions: fx.aiSessions.claudeSessions.map(({ agoMs, startedAgoMs, ...rest }) => ({
        ...rest, updatedAt: nowMs - agoMs, startedAt: nowMs - startedAgoMs,
      })),
    },
    aiUsage: { ...fx.aiUsage, claude: report(fx.aiUsage.claude), copilot: report(fx.aiUsage.copilot) },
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
const exe = join(root, "apps/astrodeck-gpui/target/debug/astrodeck-gpui.exe");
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
