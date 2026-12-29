import { cpSync, existsSync, mkdirSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, "..");
const platform = process.argv[2];
const target = process.argv[3] || "";

if (!["windows", "linux", "macos"].includes(platform)) {
  console.error(
    "[ci-collect-artifacts] Usage: node ci-collect-artifacts.mjs <windows|linux|macos> [rust-target]",
  );
  process.exit(1);
}

const gpuiTargetRoot = target
  ? path.join(rootDir, "apps", "astrodeck-gpui", "target", target, "release")
  : path.join(rootDir, "apps", "astrodeck-gpui", "target", "release");
const outputDir = path.join(rootDir, "release-artifacts", platform);
const binaryName =
  platform === "windows" ? "astrodeck-gpui.exe" : "astrodeck-gpui";
const installerPattern = {
  windows: /\.msi$/i,
  linux: /\.deb$/i,
  macos: /\.dmg$/i,
}[platform];

mkdirSync(outputDir, { recursive: true });

function copyArtifact(source, destinationName) {
  cpSync(source, path.join(outputDir, destinationName), { recursive: true });
  console.log(`[ci-collect-artifacts] ${destinationName}`);
}

const binaryPath = path.join(gpuiTargetRoot, binaryName);
if (!existsSync(binaryPath)) {
  console.error(`[ci-collect-artifacts] GPUI binary not found: ${binaryPath}`);
  process.exit(1);
}
// Linux and macOS name the program alike, and a release holds only one file per name.
const portableName =
  platform === "windows" ? binaryName : `${binaryName}-${platform}`;
copyArtifact(binaryPath, `portable-${portableName}`);

const installers = existsSync(gpuiTargetRoot)
  ? readdirSync(gpuiTargetRoot)
      .filter((name) => installerPattern.test(name))
      .map((name) => {
        const fullPath = path.join(gpuiTargetRoot, name);
        return { name, fullPath, mtime: statSync(fullPath).mtimeMs };
      })
      .sort((a, b) => b.mtime - a.mtime)
  : [];

if (installers.length === 0) {
  console.error(
    `[ci-collect-artifacts] GPUI ${platform} installer not found in ${gpuiTargetRoot}`,
  );
  process.exit(1);
}

for (const { name, fullPath } of installers) {
  // The Mac installer is named after the product, but the app's updater only takes
  // files with "gpui" in the name, as the Windows and Linux installers have.
  copyArtifact(
    fullPath,
    `installer-${name.replace(/^AstroDeck_/, "astrodeck-gpui_")}`,
  );
}

console.log(
  `[ci-collect-artifacts] Collected ${installers.length + 1} GPUI artifact(s) for ${platform}`,
);
