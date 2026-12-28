// Photographs the Svelte UI in headless Chromium with a mocked Tauri backend.
//   PLAYWRIGHT_DIR=<folder containing playwright-core> node scripts/parity/capture-tauri.mjs \
//     <out dir> [--only id,id] [--size wide]  (or --measure "css selector" to print boxes)
import { createRequire } from "node:module";
import { mkdirSync, readFileSync, readdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { build, preview } from "vite";
import { forecast, SCREENS, SETTINGS_SECTIONS, SIZES } from "./screens.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");
const args = process.argv.slice(2);
const option = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : null);
const out = resolve(args[0] && !args[0].startsWith("--") ? args[0] : join(root, ".artifacts/parity/tauri"));
const only = option("--only")?.split(",");
const sizes = SIZES.filter((size) => !option("--size") || size.name === option("--size"));

const require = createRequire(pathToFileURL(join(process.env.PLAYWRIGHT_DIR ?? root, "x.js")));
const { chromium } = require("playwright-core");

const fixtures = JSON.parse(readFileSync(join(here, "fixtures.json"), "utf8"));
const covers = Object.fromEntries(
  readdirSync(join(root, ".artifacts/parity/covers")).map((file) => [
    file.replace(".png", ""),
    `data:image/png;base64,${readFileSync(join(root, ".artifacts/parity/covers", file)).toString("base64")}`,
  ])
);
const plugins = readdirSync(join(root, "plugins")).map((id) =>
  JSON.parse(readFileSync(join(root, "plugins", id, "plugin.json"), "utf8"))
).concat(fixtures.demoPlugin);

const outDir = join(root, ".artifacts/parity/web");
if (!args.includes("--no-build")) await build({ root, logLevel: "error", build: { outDir, emptyOutDir: true } });
const server = await preview({ root, logLevel: "error", build: { outDir }, preview: { port: 4179, strictPort: true } });
const browser = await chromium.launch({ ignoreDefaultArgs: ["--hide-scrollbars"], args: ["--use-angle=d3d11", "--enable-gpu", "--ignore-gpu-blocklist"] });

async function capture(size, screen) {
  const context = await browser.newContext({
    serviceWorkers: "block",
    viewport: { width: size.width, height: size.height },
    colorScheme: "dark",
    locale: "sv-SE",
    reducedMotion: "no-preference",
  });
  context.setDefaultTimeout(8000);
  const page = await context.newPage();
  page.on("pageerror", (error) => console.error(`${screen.id}: ${error.message}`));
  await page.clock.setFixedTime(new Date(fixtures.now));
  // Everything but the local preview server is served from fixtures, so captures never hold
  // real weather, addresses or account data.
  await context.route((url) => url.hostname !== "localhost", (route) => {
    const url = route.request().url();
    const headers = { "access-control-allow-origin": "*" };
    if (url.includes("geojs.io")) return route.fulfill({ json: fixtures.geo, headers });
    if (url.includes("open-meteo.com")) return route.fulfill({ json: forecast(fixtures, screen), headers });
    if (url.includes("cdn-cgi/trace")) return route.fulfill({ body: `ip=${fixtures.publicIp}\n`, headers });
    return route.fulfill({ status: 200, contentType: "text/html", body: "" });
  });
  await page.addInitScript(
    ([parity, hue]) => {
      window.__PARITY__ = parity;
      Math.random = () => hue / 360;
    },
    [{ fixtures, covers, plugins, scene: "clock", ...screen }, fixtures.homeHue]
  );
  await page.addInitScript({ path: join(here, "mock-tauri.js") });
  await page.goto("http://localhost:4179/");
  await page.waitForSelector(".side-nav-btn");
  // Dispatched, not positioned: at 800x600 the volume button covers part of the control row.
  const click = (selector, nth = 0) => page.locator(selector).nth(nth).dispatchEvent("click");
  if (!screen.update && !screen.scene) await click(`.side-nav-btn[aria-label="${screen.nav}"]`);
  await page.mouse.move(size.width - 3, 3);
  if (screen.update && screen.section) {
    await click(".update-modal-close");
    await click('.side-nav-btn[aria-label="Settings"]');
  }
  if (screen.section) await click(".settings-nav-list button", SETTINGS_SECTIONS.indexOf(screen.section));
  await page.waitForTimeout(500);
  for (const selector of screen.click ?? []) await click(selector);
  if (screen.spotifyStatus) {
    await page.evaluate(
      ([status, cover]) => window.__PARITY_EMIT__("spotify-status", { ...status, currentCoverArtUrl: cover }),
      [fixtures.spotify, covers.spotify]
    );
    await page.waitForTimeout(200);
  }
  if (screen.scroll) {
    await page.locator(".settings-main").evaluate((view, to) => (view.scrollTop = to === "end" ? view.scrollHeight : to), screen.scroll);
  }
  await page.waitForTimeout(screen.click ? 900 : 1200);
  await page.waitForFunction(() => window.__PARITY_SCENES_DONE__(), null, { timeout: 20_000 });
  const measure = option("--measure");
  if (measure) {
    const boxes = await page.locator(measure).evaluateAll((found) =>
      found.map((node) => {
        const { x, y, width, height } = node.getBoundingClientRect();
        return `${[x, y, width, height].map((side) => side.toFixed(2)).join(" ")}  ${node.textContent.trim().slice(0, 40)}`;
      })
    );
    console.log(`${screen.id} ${size.name}\n${boxes.join("\n")}`);
    return context.close();
  }
  await page.screenshot({ path: join(out, size.name, `${screen.id}.png`) });
  const unknown = await page.evaluate(() => [...new Set(window.__PARITY_UNKNOWN__)]);
  if (unknown.length) console.error(`${screen.id}: unmocked ${unknown.join(", ")}`);
  await context.close();
}

const jobs = sizes.flatMap((size) => {
  mkdirSync(join(out, size.name), { recursive: true });
  return SCREENS.filter((screen) => !only || only.includes(screen.id)).map((screen) => [size, screen]);
});
let failed = 0;
await Promise.all(
  Array.from({ length: 6 }, async () => {
    for (let job = jobs.shift(); job; job = jobs.shift()) {
      await capture(...job).catch((error) => {
        failed += 1;
        console.error(`${job[1].id} (${job[0].name}): ${error.message.split("\n")[0]}`);
      });
    }
  })
);
await browser.close();
server.httpServer.close();
process.exit(failed ? 1 : 0);
