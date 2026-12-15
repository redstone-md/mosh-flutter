#!/usr/bin/env node
// Says what a fresh checkout still lacks before its tests can run, and the
// command that provides it. A missing piece otherwise shows as a build error
// deep inside a dependency (atk-sys, alsa-sys, "Moss checkout not found").
//
//   node scripts/doctor.mjs            everything
//   node scripts/doctor.mjs flutter    widget tests and scripts/scene.mjs
//   node scripts/doctor.mjs core       cargo tests of mosh-core
//
// Exit code 1 when something is missing. It changes nothing itself.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const REPO = fileURLToPath(new URL("../", import.meta.url));
const SCOPES = ["flutter", "core"];

/** What the checks ask of the machine; tests replace it. */
export const machine = {
  platform: process.platform,
  // Go answers `go version` and refuses `--version`.
  has: (command) => spawnSync(command, [command === "go" ? "version" : "--version"],
    { stdio: "ignore", shell: process.platform === "win32" }).status === 0,
  pkg: (name) => spawnSync("pkg-config", ["--exists", name], { stdio: "ignore" }).status === 0,
  exists: (relative) => fs.existsSync(path.join(REPO, relative)),
  files: (relative) => (fs.existsSync(path.join(REPO, relative)) ? fs.readdirSync(path.join(REPO, relative)) : []),
  read: (relative) => fs.readFileSync(path.join(REPO, relative), "utf8"),
  flutterVersion() {
    const result = spawnSync("flutter", ["--version", "--machine"], { encoding: "utf8", shell: process.platform === "win32" });
    return result.status === 0 ? JSON.parse(result.stdout).frameworkVersion : null;
  },
};

function linuxLibrary(on, pkg, apt, why) {
  return { name: `${pkg} headers (${why})`, ok: on.platform !== "linux" || on.pkg(pkg), fix: `sudo apt-get install -y ${apt}` };
}

function flutterChecks(on) {
  const pinned = JSON.parse(on.read(".fvmrc")).flutter;
  const found = on.flutterVersion();
  return [
    { name: `Flutter ${pinned} on PATH${found && found !== pinned ? ` (found ${found})` : ""}`, ok: found === pinned,
      fix: `install Flutter ${pinned}, the version .fvmrc pins` },
    { name: "rustup (flutter test builds native-asset hooks through it)", ok: on.has("rustup"), fix: "install rustup from https://rustup.rs" },
    linuxLibrary(on, "gtk+-3.0", "libgtk-3-dev", "super_native_extensions builds against GTK"),
  ];
}

function coreChecks(on) {
  // The name scripts/moss-prepare.mjs builds here: another system's library
  // left in the directory is not one this machine can load.
  const library = { win32: "moss.dll", darwin: "libmoss.dylib" }[on.platform] ?? "libmoss.so";
  const runtime = on.files("moss-runtime").includes(library);
  return [
    { name: "cargo", ok: on.has("cargo"), fix: "install rustup from https://rustup.rs; rust-toolchain.toml pins the version" },
    { name: "Moss submodule checked out", ok: on.exists("moss/go.mod"), fix: "git submodule update --init moss" },
    { name: "Go, to build the Moss library", ok: runtime || on.has("go"), fix: "install Go 1.25 or later" },
    { name: "Moss library built", ok: runtime, fix: "node scripts/moss-prepare.mjs" },
    { name: "patched OpenMLS sources", ok: on.exists("third_party/openmls/Cargo.toml"), fix: "node scripts/openmls-prepare.mjs" },
    linuxLibrary(on, "alsa", "libasound2-dev", "cpal records and plays through ALSA"),
    linuxLibrary(on, "libudev", "libudev-dev", "the camera helper lists devices through udev"),
  ];
}

/** The checks of [scopes] against [on], in the order to fix them. */
export function checks(scopes, on = machine) {
  const unknown = scopes.filter((scope) => !SCOPES.includes(scope));
  if (unknown.length) throw new Error(`Unknown scope: ${unknown.join(", ")}. Scopes: ${SCOPES.join(", ")}`);
  const wanted = scopes.length ? scopes : SCOPES;
  return [...(wanted.includes("flutter") ? flutterChecks(on) : []), ...(wanted.includes("core") ? coreChecks(on) : [])];
}

/** One line per check, and the fix under each that failed. */
export function report(results) {
  return results.flatMap(({ name, ok, fix }) => (ok ? [`ok       ${name}`] : [`MISSING  ${name}`, `         fix: ${fix}`]));
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  try {
    const results = checks(process.argv.slice(2));
    console.log(report(results).join("\n"));
    process.exit(results.every((result) => result.ok) ? 0 : 1);
  } catch (error) {
    console.error(`doctor: ${error.message}`);
    process.exit(1);
  }
}
