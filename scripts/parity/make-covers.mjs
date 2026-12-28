// Writes the synthetic cover art used by both sides of the parity comparison.
import sharp from "sharp";
import { mkdirSync } from "node:fs";
import { join } from "node:path";

const dir = process.argv[2];
mkdirSync(dir, { recursive: true });
const covers = {
  media: ["#1b2a6b", "#e0457b", "#f6b23c"],
  spotify: ["#0f5257", "#e9724c", "#ffc857"],
  youtube: ["#3a1d5c", "#c0392b", "#f0e2c0"],
  a: ["#114b5f", "#88d498", "#f3e9d2"],
  b: ["#2d1e2f", "#f15946", "#f9c22e"],
  c: ["#003049", "#d62828", "#fcbf49"],
};
for (const [name, [bg, one, two]] of Object.entries(covers)) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="640">
    <rect width="640" height="640" fill="${bg}"/>
    <circle cx="250" cy="270" r="190" fill="${one}"/>
    <rect x="320" y="330" width="240" height="240" fill="${two}"/></svg>`;
  await sharp(Buffer.from(svg)).png().toFile(join(dir, `${name}.png`));
}
