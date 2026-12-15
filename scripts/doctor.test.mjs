import assert from "node:assert/strict";
import test from "node:test";
import { checks, report } from "./doctor.mjs";

/** A Linux machine with everything in place, less what [missing] names. */
function linux(missing = {}) {
  const lacks = (kind, name) => (missing[kind] ?? []).includes(name);
  return {
    platform: missing.platform ?? "linux",
    has: (command) => !lacks("commands", command),
    pkg: (name) => !lacks("packages", name),
    exists: (relative) => !lacks("paths", relative),
    files: (relative) => (lacks("paths", relative) ? [] : ["libmoss.so", "libmoss.dylib"]),
    read: () => '{"flutter": "3.44.8"}',
    flutterVersion: () => ("flutter" in missing ? missing.flutter : "3.44.8"),
  };
}

const failed = (results) => results.filter((result) => !result.ok).map((result) => result.fix);

test("a prepared machine passes every check", () => {
  assert.deepEqual(failed(checks([], linux())), []);
});

test("a fresh Linux checkout is told its three missing pieces and their commands", () => {
  const fresh = linux({ packages: ["gtk+-3.0", "alsa", "libudev"], paths: ["moss/go.mod", "moss-runtime"] });
  assert.deepEqual(failed(checks([], fresh)), [
    "sudo apt-get install -y libgtk-3-dev",
    "git submodule update --init moss",
    "node scripts/moss-prepare.mjs",
    "sudo apt-get install -y libasound2-dev",
    "sudo apt-get install -y libudev-dev",
  ]);
});

test("a scope leaves the other one's checks out", () => {
  const fresh = linux({ packages: ["gtk+-3.0", "alsa"] });
  assert.deepEqual(failed(checks(["flutter"], fresh)), ["sudo apt-get install -y libgtk-3-dev"]);
  assert.deepEqual(failed(checks(["core"], fresh)), ["sudo apt-get install -y libasound2-dev"]);
  assert.throws(() => checks(["android"], fresh), /Unknown scope: android/);
});

test("another Flutter than the pinned one is named", () => {
  const [flutter] = checks(["flutter"], linux({ flutter: "3.40.0" }));
  assert.equal(flutter.ok, false);
  assert.match(flutter.name, /Flutter 3\.44\.8 on PATH \(found 3\.40\.0\)/);
  assert.equal(checks(["flutter"], linux({ flutter: null }))[0].ok, false);
});

test("Go is asked for only while the Moss library is still to be built", () => {
  assert.deepEqual(failed(checks(["core"], linux({ commands: ["go"] }))), []);
  assert.deepEqual(failed(checks(["core"], linux({ commands: ["go"], paths: ["moss-runtime"] }))),
    ["install Go 1.25 or later", "node scripts/moss-prepare.mjs"]);
});

test("another system's Moss library does not count as built", () => {
  const leftover = { ...linux(), files: () => ["moss.dll", "libmoss.dylib"] };
  assert.deepEqual(failed(checks(["core"], leftover)), ["node scripts/moss-prepare.mjs"]);
  assert.deepEqual(failed(checks(["core"], { ...leftover, platform: "win32" })), []);
});

test("system headers are a Linux matter", () => {
  const mac = linux({ platform: "darwin", packages: ["gtk+-3.0", "alsa", "libudev"] });
  assert.deepEqual(failed(checks([], mac)), []);
});

test("the report puts the fix under what is missing", () => {
  assert.deepEqual(report([{ name: "cargo", ok: true, fix: "x" }, { name: "Moss library built", ok: false, fix: "node scripts/moss-prepare.mjs" }]),
    ["ok       cargo", "MISSING  Moss library built", "         fix: node scripts/moss-prepare.mjs"]);
});
