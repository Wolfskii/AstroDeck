// Builds a contact sheet, or (with two folders) side-by-side pairs plus a mean pixel difference.
//   node scripts/parity/sheet.mjs <out.png> <tauri dir> [gpui dir] --ids a,b,c [--width 640]
import sharp from "sharp";
import { existsSync } from "node:fs";
import { join } from "node:path";

const args = process.argv.slice(2);
const option = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : null);
const positional = args.filter((arg, i) => !arg.startsWith("--") && !args[i - 1]?.startsWith("--"));
const [out, ...dirs] = positional;
const ids = option("--ids").split(",");
const width = Number(option("--width") ?? 640);
const columns = dirs.length > 1 ? dirs.length : Number(option("--columns") ?? 3);

const tiles = [];
for (const id of ids) {
  const files = dirs.map((dir) => join(dir, `${id}.png`));
  for (const file of files) tiles.push(existsSync(file) ? await sharp(file).resize({ width }).removeAlpha().png().toBuffer() : null);
  if (dirs.length === 2 && files.every(existsSync)) {
    const [a, b] = await Promise.all(files.map((file) => sharp(file).removeAlpha().raw().toBuffer({ resolveWithObject: true })));
    if (a.info.width === b.info.width && a.info.height === b.info.height) {
      let sum = 0;
      for (let i = 0; i < a.data.length; i += 1) sum += Math.abs(a.data[i] - b.data[i]);
      console.log(`${id.padEnd(26)} mean diff ${(sum / a.data.length).toFixed(2)}`);
    } else console.log(`${id.padEnd(26)} size ${a.info.width}x${a.info.height} vs ${b.info.width}x${b.info.height}`);
  }
}
const first = await sharp(tiles.find(Boolean)).metadata();
const gap = 6;
const rows = Math.ceil(tiles.length / columns);
await sharp({
  create: { width: columns * (first.width + gap), height: rows * (first.height + gap), channels: 3, background: "#ff00ff" },
})
  .composite(tiles.flatMap((input, i) =>
    input ? [{ input, left: (i % columns) * (first.width + gap), top: Math.floor(i / columns) * (first.height + gap) }] : []))
  .png()
  .toFile(out);
