// Exports the background shaders of the Svelte app, with the uniform values they get, for GPUI.
//   node scripts/parity/gen-scenes.mjs
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const out = join(root, "apps/astrodeck-gpui/src/scene/shaders");
mkdirSync(out, { recursive: true });

const server = await createServer({
  root, configFile: false, logLevel: "error", appType: "custom", server: { middlewareMode: true, hmr: false, ws: false },
  optimizeDeps: { noDiscovery: true, include: [] },
});
globalThis.HTMLImageElement ??= class {};
const { fragmentForStyle, uniformsForStyle } = await server.ssrLoadModule("/src/lib/shaderBackground.ts");
const { SCENE_BACKGROUND_IDS, usesThreeBackground } = await server.ssrLoadModule("/src/lib/sceneBackgrounds.ts");
await server.close();

const palettes = [
  ["#3d4a7a", "#1a2a44", "#5a3d6e", "#12141c"],
  ["#0d4247", "#bd5d3e", "#d1a348", "#0d4247", "#d1a348"],
  ["#ffffff", "#808080", "#101010", "#e0e0e0"],
];
const uniforms = {};
for (const id of SCENE_BACKGROUND_IDS) {
  const shader = fragmentForStyle(id);
  if (usesThreeBackground(id) || !shader) continue;
  writeFileSync(join(out, `${id}.frag`), `${shader.trim()}\n`);
  uniforms[id] = palettes.map((palette) => ({ palette, ...uniformsForStyle(id, palette) }));
}
writeFileSync(join(out, "uniforms.json"), `${JSON.stringify(uniforms, null, 1)}\n`);

const dist = join(root, "node_modules/@paper-design/shaders/dist");
const vertex = readFileSync(join(dist, "vertex-shader.js"), "utf8").match(/vertexShaderSource = `([^`]*)`/)[1];
writeFileSync(join(out, "paper.vert"), `${vertex.trim()}\n`);
const noise = readFileSync(join(dist, "get-shader-noise-texture.js"), "utf8").match(/base64,([^"]+)"/)[1];
writeFileSync(join(out, "noise.png"), Buffer.from(noise, "base64"));
