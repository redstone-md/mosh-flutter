#!/usr/bin/env node
// Renders the shipping Flutter screens to PNG, with the real widgets and
// fictional data, without Rust and without Figma: what a change to the UI
// looks like, as a file a reviewer can open.
//
//   node scripts/scene.mjs list [area ...]
//   node scripts/scene.mjs render <area> [scene-id ...] [--device desktop|mobile|both]
//   node scripts/scene.mjs diff [area ...] [--base <ref>] [--device desktop|mobile|both]
//
// `list` prints every scene: area, id, form factors and title. `render`
// prints the PNG of each scene it drew. `diff` draws the scenes at the merge
// base with <ref> (origin/main by default) and in the working tree, and
// copies each scene whose pixels differ to
// build/scenes/diff/<area>/<device>/<id>/{before,after}.png.
//
// The scenes are the Figma capture's, scripts/figma-capture/scenarios/: add
// a screen state there and it is listed here. Needs Flutter on PATH; run
// `node scripts/doctor.mjs flutter` when it does not start.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { AREAS, REPO } from "./figma-capture/areas.mjs";

const AREA_NAMES = AREAS.map((entry) => entry.area);
const DEVICES = ["desktop", "mobile"];
const CAPTURE = path.join("build", "figma-capture");
const BASE_TREE = path.join(REPO, "build", "scenes", "base");
const DIFF_OUT = path.join(REPO, "build", "scenes", "diff");

/** The command line as { command, names, devices, base }; throws on misuse. */
export function parseArgs(argv) {
  const [command, ...rest] = argv;
  if (!["list", "render", "diff"].includes(command)) throw new Error(`Unknown command: ${command ?? "(none)"}`);
  const options = { device: "both", base: "origin/main" };
  const names = [];
  for (let i = 0; i < rest.length; i++) {
    const option = rest[i].startsWith("--") ? rest[i].slice(2) : null;
    if (option === null) names.push(rest[i]);
    else if (option in options && rest[i + 1]) options[option] = rest[++i];
    else throw new Error(`Unknown or incomplete option: ${rest[i]}`);
  }
  if (options.device !== "both" && !DEVICES.includes(options.device)) throw new Error(`Unknown device: ${options.device}`);
  const devices = options.device === "both" ? DEVICES : [options.device];
  return { command, names, devices, base: options.base };
}

/** The areas named in [names], or all of them; throws on an unknown one. */
export function pickAreas(names) {
  const unknown = names.filter((name) => !AREA_NAMES.includes(name));
  if (unknown.length) throw new Error(`Unknown area: ${unknown.join(", ")}. Areas: ${AREA_NAMES.join(", ")}`);
  return names.length ? names : AREA_NAMES;
}

/** `03-dm-thread` -> `dm-thread`: a scene keeps its id when others move. */
export function sceneId(directory) {
  return directory.replace(/^\d+-/, "");
}

/** Sorts scene keys by how their hashes differ between two renders. */
export function compareScenes(before, after) {
  const result = { changed: [], added: [], removed: [], same: [] };
  for (const [key, hash] of after) {
    if (!before.has(key)) result.added.push(key);
    else result[before.get(key) === hash ? "same" : "changed"].push(key);
  }
  for (const key of before.keys()) if (!after.has(key)) result.removed.push(key);
  return result;
}

function run(command, args, cwd) {
  const result = spawnSync(command, args, { cwd, stdio: "inherit", shell: process.platform === "win32" });
  if (result.error) throw new Error(`${command}: ${result.error.message}. Run node scripts/doctor.mjs flutter`);
  return result.status;
}

function git(args) {
  const result = spawnSync("git", args, { cwd: REPO, encoding: "utf8" });
  if (result.status !== 0) throw new Error(`git ${args.join(" ")}: ${result.stderr.trim()}`);
  return result.stdout.trim();
}

/** Whether the packages were resolved after the pubspec last changed. */
export function packagesCurrent(tree) {
  const changed = (file) => fs.statSync(path.join(tree, file), { throwIfNoEntry: false })?.mtimeMs;
  const resolved = changed(path.join(".dart_tool", "package_config.json"));
  return resolved !== undefined && ["pubspec.yaml", "pubspec.lock"].every((file) => (changed(file) ?? 0) <= resolved);
}

/**
 * What `flutter test --no-pub` leaves out: packages when the pubspec is
 * newer than their resolution, and the localizations on every run, or a
 * changed ARB would draw its old text.
 */
function prepare(tree) {
  if (!packagesCurrent(tree) && run("flutter", ["pub", "get"], tree) !== 0) throw new Error("flutter pub get failed");
  if (run("flutter", ["gen-l10n"], tree) !== 0) throw new Error("flutter gen-l10n failed");
}

/** One `flutter test` over the areas' scenarios; one form factor per run. */
function flutterTest(tree, areas, defines) {
  prepare(tree);
  const files = areas.map((area) => `scripts/figma-capture/scenarios/${area}_test.dart`);
  const flags = ["SETUP_PREVIEW=true", ...defines].map((define) => `--dart-define=${define}`);
  return run("flutter", ["test", "--no-pub", "--reporter=failures-only", ...files, ...flags], tree);
}

/** `area/device/id` -> ref.png for every scene of [areas] drawn since [since]. */
function rendered(tree, areas, devices, since = 0) {
  const scenes = new Map();
  for (const area of areas) for (const device of devices) {
    const root = path.join(tree, CAPTURE, area, device);
    if (!fs.existsSync(root)) continue;
    for (const directory of fs.readdirSync(root).sort()) {
      const png = path.join(root, directory, "ref.png");
      if (fs.existsSync(png) && fs.statSync(png).mtimeMs >= since) scenes.set(`${area}/${device}/${sceneId(directory)}`, png);
    }
  }
  return scenes;
}

function renderAll(tree, areas, devices, ids = []) {
  const since = Date.now() - 1000;
  let failed = false;
  for (const device of devices) {
    const defines = [`FIGMA_DEVICE=${device}`, ...(ids.length ? [`SCENE_ONLY=${ids.join(",")}`] : [])];
    failed = flutterTest(tree, areas, defines) !== 0 || failed;
  }
  return { scenes: rendered(tree, areas, devices, since), failed };
}

function list(areas) {
  if (flutterTest(REPO, areas, ["SCENE_LIST=true"]) !== 0) throw new Error("Listing the scenes failed");
  for (const area of areas) {
    const scenes = JSON.parse(fs.readFileSync(path.join(REPO, CAPTURE, area, "scenes.json"), "utf8"));
    console.log(`${area} (scripts/figma-capture/scenarios/${area}_test.dart)`);
    for (const scene of scenes) console.log(`  ${scene.id.padEnd(34)} ${scene.devices.join("+").padEnd(15)} ${scene.title}`);
  }
}

function render(names, devices) {
  if (!names.length) throw new Error("render needs an area");
  const [area, ...ids] = names;
  const { scenes, failed } = renderAll(REPO, pickAreas([area]), devices, ids);
  for (const png of scenes.values()) console.log(path.relative(REPO, png));
  const missing = ids.filter((id) => ![...scenes.keys()].some((key) => key.endsWith(`/${id}`)));
  if (missing.length) {
    throw new Error(`Not drawn in ${area} for ${devices.join(" or ")}: ${missing.join(", ")}. ` +
      `node scripts/scene.mjs list ${area} names each scene and its form factors`);
  }
  if (failed) throw new Error("A scene failed to render");
}

/** A second checkout at [commit], kept between runs for its build caches. */
function baseTree(commit) {
  if (fs.existsSync(BASE_TREE)) git(["-C", BASE_TREE, "checkout", "--detach", "--force", commit]);
  else git(["worktree", "add", "--detach", BASE_TREE, commit]);
  // The base may pin other packages than the last one drawn here.
  if (run("flutter", ["pub", "get"], BASE_TREE) !== 0) throw new Error("flutter pub get failed at the base");
  return BASE_TREE;
}

function hashes(scenes) {
  return new Map([...scenes].map(([key, png]) => [key, createHash("sha256").update(fs.readFileSync(png)).digest("hex")]));
}

function copyPair(key, before, after) {
  const directory = path.join(DIFF_OUT, key);
  fs.mkdirSync(directory, { recursive: true });
  if (before) fs.copyFileSync(before, path.join(directory, "before.png"));
  if (after) fs.copyFileSync(after, path.join(directory, "after.png"));
  return path.relative(REPO, directory);
}

function diff(names, devices, base) {
  const areas = pickAreas(names);
  const commit = git(["merge-base", base, "HEAD"]);
  const before = renderAll(baseTree(commit), areas, devices);
  const after = renderAll(REPO, areas, devices);
  const result = compareScenes(hashes(before.scenes), hashes(after.scenes));
  // Pairs of an earlier comparison would read as this one's.
  for (const area of areas) for (const device of devices) {
    fs.rmSync(path.join(DIFF_OUT, area, device), { recursive: true, force: true });
  }
  for (const kind of ["changed", "added", "removed"]) {
    for (const key of result[kind]) console.log(`${kind.padEnd(8)} ${copyPair(key, before.scenes.get(key), after.scenes.get(key))}`);
  }
  console.log(`${result.changed.length} changed, ${result.added.length} added, ${result.removed.length} removed, ` +
    `${result.same.length} identical since ${commit.slice(0, 8)}`);
  if (before.failed || after.failed) throw new Error("A scene failed to render; the comparison is incomplete");
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  try {
    const { command, names, devices, base } = parseArgs(process.argv.slice(2));
    if (command === "list") list(pickAreas(names));
    else if (command === "render") render(names, devices);
    else diff(names, devices, base);
  } catch (error) {
    console.error(`scene: ${error.message}`);
    process.exit(1);
  }
}
