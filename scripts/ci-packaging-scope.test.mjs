import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { packagingScope } from "./ci-packaging-scope.mjs";

const script = fileURLToPath(new URL("./ci-packaging-scope.mjs", import.meta.url));
const none = { windows: false, macos: false, ios: false };
const all = { windows: true, macos: true, ios: true };

test("Dart, test and documentation changes need no packaging proof", () => {
  assert.deepEqual(packagingScope(["lib/src/app.dart", "test/app_test.dart", "docs/testing.md", "README.md",
    "integration_test/support/peer.dart", "android/app/build.gradle"]), none);
});

test("core sources need only the iOS proof, which alone compiles them for iOS", () => {
  assert.deepEqual(packagingScope(["mosh-core/src/api/private_dm.rs", "mosh-core/tests/tor_dm.rs", "lib/a.dart"]),
    { windows: false, macos: false, ios: true });
});

test("a platform folder needs its own proof", () => {
  assert.deepEqual(packagingScope(["windows/runner/main.cpp"]), { windows: true, macos: false, ios: false });
  assert.deepEqual(packagingScope(["macos/Runner/AppDelegate.swift"]), { windows: false, macos: true, ios: false });
  assert.deepEqual(packagingScope(["ios/Runner/Info.plist"]), { windows: false, macos: false, ios: true });
});

test("anything not known to be unrelated keeps every proof", () => {
  for (const file of [".github/workflows/ci.yml", "scripts/macos-package.sh", "pubspec.lock", "mosh-core/Cargo.lock",
    "mosh-core/build.rs", "runner_shared/apple/CallVideoTexture.swift", "moss", "assets/icon.png", "rust_builder/pubspec.yaml"]) {
    assert.deepEqual(packagingScope(["lib/a.dart", file]), all, file);
  }
});

test("an empty change needs no packaging proof", () => {
  assert.deepEqual(packagingScope([]), none);
});

test("the command prints one output line per proof", () => {
  const run = (args, input) => spawnSync(process.execPath, [script, ...args], { input, encoding: "utf8" }).stdout;
  assert.equal(run([], "lib/a.dart\nmosh-core/src/lib.rs\n"), "windows=false\nmacos=false\nios=true\n");
  assert.equal(run(["--all"], ""), "windows=true\nmacos=true\nios=true\n");
});
