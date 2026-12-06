// Builds the watchdog and copies it where Tauri's externalBin expects it:
// src-tauri/binaries/opengalvo-watchdog-<target-triple>[.exe]
import { execSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const triple = /^host:\s*(\S+)/m.exec(execSync("rustc -vV", { encoding: "utf8" }))?.[1];
if (!triple) throw new Error("could not determine host target triple from `rustc -vV`");

const build = spawnSync("cargo", ["build", "-p", "watchdog", "--release"], { cwd: root, stdio: "inherit" });
if (build.status !== 0) process.exit(build.status ?? 1);

const ext = process.platform === "win32" ? ".exe" : "";
const src = join(root, "target", "release", `opengalvo-watchdog${ext}`);
const destDir = join(root, "src-tauri", "binaries");
const dest = join(destDir, `opengalvo-watchdog-${triple}${ext}`);
mkdirSync(destDir, { recursive: true });
copyFileSync(src, dest);
console.log(`watchdog: ${dest}`);
