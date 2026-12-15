import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { compareScenes, packagesCurrent, parseArgs, pickAreas, sceneId } from "./scene.mjs";

const script = fileURLToPath(new URL("./scene.mjs", import.meta.url));

test("a command line names its command, scenes, form factors and base", () => {
  assert.deepEqual(parseArgs(["render", "conversation", "dm-thread", "--device", "mobile"]),
    { command: "render", names: ["conversation", "dm-thread"], devices: ["mobile"], base: "origin/main" });
  assert.deepEqual(parseArgs(["diff", "--base", "v0.38.0"]),
    { command: "diff", names: [], devices: ["desktop", "mobile"], base: "v0.38.0" });
});

test("misuse is refused before anything renders", () => {
  assert.throws(() => parseArgs([]), /Unknown command: \(none\)/);
  assert.throws(() => parseArgs(["capture"]), /Unknown command: capture/);
  assert.throws(() => parseArgs(["render", "chats", "--device", "watch"]), /Unknown device: watch/);
  assert.throws(() => parseArgs(["render", "chats", "--device"]), /incomplete option: --device/);
  assert.throws(() => parseArgs(["list", "--verbose"]), /Unknown or incomplete option: --verbose/);
  assert.throws(() => pickAreas(["chat"]), /Unknown area: chat\. Areas: onboarding, chats/);
  const run = spawnSync(process.execPath, [script, "render", "nowhere"], { encoding: "utf8" });
  assert.equal(run.status, 1);
  assert.match(run.stderr, /scene: Unknown area: nowhere/);
});

test("no area means every area, in canvas order", () => {
  assert.deepEqual(pickAreas([]), ["onboarding", "chats", "conversation", "calls", "settings", "account"]);
  assert.deepEqual(pickAreas(["calls"]), ["calls"]);
});

test("a scene keeps its id when scenes before it are added or removed", () => {
  assert.equal(sceneId("03-dm-thread"), "dm-thread");
  assert.equal(sceneId("112-group-2fa-prompt"), "group-2fa-prompt");
});

test("renders are compared scene by scene", () => {
  const before = new Map([["a/desktop/one", "1"], ["a/desktop/two", "2"], ["a/desktop/gone", "3"]]);
  const after = new Map([["a/desktop/one", "1"], ["a/desktop/two", "9"], ["a/desktop/new", "4"]]);
  assert.deepEqual(compareScenes(before, after),
    { changed: ["a/desktop/two"], added: ["a/desktop/new"], removed: ["a/desktop/gone"], same: ["a/desktop/one"] });
});

test("packages are resolved again once the pubspec is newer than them", (t) => {
  const tree = fs.mkdtempSync(path.join(os.tmpdir(), "scene-packages-"));
  t.after(() => fs.rmSync(tree, { recursive: true, force: true }));
  const write = (file, seconds) => {
    fs.mkdirSync(path.dirname(path.join(tree, file)), { recursive: true });
    fs.writeFileSync(path.join(tree, file), "");
    fs.utimesSync(path.join(tree, file), seconds, seconds);
  };
  write("pubspec.yaml", 1000);
  write("pubspec.lock", 1000);
  assert.equal(packagesCurrent(tree), false, "never resolved");
  write(".dart_tool/package_config.json", 2000);
  assert.equal(packagesCurrent(tree), true);
  write("pubspec.lock", 3000);
  assert.equal(packagesCurrent(tree), false, "the lockfile changed since");
});
