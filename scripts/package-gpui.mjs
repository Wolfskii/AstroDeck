import {
  cpSync,
  existsSync,
  mkdirSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const manifestPath = path.join(rootDir, "apps", "astrodeck-gpui", "Cargo.toml");
const artifactsRoot = path.join(rootDir, ".artifacts");
const hostPlatforms = { win32: "windows", darwin: "macos", linux: "linux" };
const formats = { windows: "wix", macos: "dmg", linux: "deb" };
const extensions = { windows: ".msi", macos: ".dmg", linux: ".deb" };

function argsFrom(argv) {
  const options = {
    platform: hostPlatforms[process.platform],
    target: "",
    clean: false,
  };
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--platform" && argv[i + 1]) options.platform = argv[++i];
    else if (argv[i] === "--target" && argv[i + 1]) options.target = argv[++i];
    else if (argv[i] === "--clean") options.clean = true;
  }
  return options;
}

function run(command, args) {
  const result = spawnSync(command, args, {
    cwd: rootDir,
    stdio: "inherit",
    shell: process.platform === "win32",
  });
  if (result.status !== 0) process.exit(result.status ?? 1);
}

function runQuiet(command, args) {
  return spawnSync(command, args, {
    cwd: rootDir,
    stdio: "ignore",
    shell: process.platform === "win32",
  }).status === 0;
}

function main() {
  const { platform, target, clean } = argsFrom(process.argv.slice(2));
  const hostPlatform = hostPlatforms[process.platform];
  if (!hostPlatform) throw new Error(`Unsupported host platform: ${process.platform}`);
  if (!formats[platform]) throw new Error(`Unsupported target platform: ${platform}`);
  if (platform !== hostPlatform) {
    throw new Error(`GPUI ${platform} packages must be built on a ${platform} host.`);
  }

  const cargoTarget = target ? ["--target", target] : [];
  console.log(`[package:gpui] platform=${platform}${target ? ` target=${target}` : " native target"}`);

  if (process.env.GITHUB_ACTIONS !== "true") {
    run("node", ["scripts/sync-version.mjs", "--bump-dev"]);
  }
  if (clean) run("cargo", ["clean", "--manifest-path", manifestPath, ...cargoTarget]);
  run("cargo", [
    "build",
    "--locked",
    "--release",
    "--manifest-path",
    manifestPath,
    ...cargoTarget,
  ]);
  if (!runQuiet("cargo", ["packager", "--version"])) {
    run("cargo", ["install", "cargo-packager", "--locked", "--version", "0.11.8"]);
  }
  run("cargo", [
    "packager",
    "--release",
    "--manifest-path",
    manifestPath,
    "--formats",
    formats[platform],
    ...cargoTarget,
  ]);

  const outputDir = path.join(
    rootDir,
    "apps",
    "astrodeck-gpui",
    "target",
    ...(target ? [target] : []),
    "release",
  );
  const destinationDir = path.join(artifactsRoot, platform);
  if (!existsSync(outputDir)) throw new Error(`Missing GPUI output directory: ${outputDir}`);
  mkdirSync(destinationDir, { recursive: true });
  for (const name of readdirSync(destinationDir)) {
    const fullPath = path.join(destinationDir, name);
    if (name.startsWith("installer-") || name.startsWith("portable-")) {
      rmSync(fullPath, { recursive: true, force: true });
    }
  }

  let copied = 0;
  for (const name of readdirSync(outputDir)) {
    const source = path.join(outputDir, name);
    const isAppBundle = platform === "macos" && name.endsWith(".app") && statSync(source).isDirectory();
    const isInstaller = name.toLowerCase().endsWith(extensions[platform]);
    if (isAppBundle || isInstaller) {
      const prefix = isInstaller ? "installer-" : "portable-";
      cpSync(source, path.join(destinationDir, `${prefix}${name}`), { recursive: true });
      copied += 1;
    }
  }
  if (copied === 0) throw new Error(`No GPUI ${extensions[platform]} package found in ${outputDir}`);

  writeFileSync(
    path.join(destinationDir, "build-info.json"),
    `${JSON.stringify({ platform, target: target || null, app: "GPUI", builtAt: new Date().toISOString() }, null, 2)}\n`,
    "utf8",
  );
  console.log(`[package:gpui] copied ${copied} package(s) to ${destinationDir}`);
}

main();
