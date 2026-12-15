#!/usr/bin/env node
// Says which release packaging proofs a pull request needs, from the paths
// it changes. A proof is skipped only when every changed path is known to be
// proven elsewhere on the pull request or not to reach that package; any
// other path, a workflow or a script included, keeps all three.
//
//   git diff --name-only HEAD^1 HEAD | node scripts/ci-packaging-scope.mjs
//   node scripts/ci-packaging-scope.mjs --all
//
// Prints `windows=`, `macos=` and `ios=` lines for $GITHUB_OUTPUT.
import path from "node:path";
import { pathToFileURL } from "node:url";

// Dart sources compile the same for every platform and the widget tests,
// the Windows integration build and the Android APK already compile them.
const NO_PACKAGE = [/^docs\//, /\.md$/, /^lib\//, /^test\//, /^integration_test\//, /^native_test\//, /^mosh-core\/tests\//,
  /^android\//, /^linux\//, /^fdroid\//, /^fastlane\//];

// rust-core and the integration test compile the core on Windows,
// rust-core-macos on macOS. Nothing else compiles it for iOS.
const CORE_SOURCES = [/^mosh-core\/src\//];

const UNRELATED = {
  windows: [...NO_PACKAGE, ...CORE_SOURCES, /^macos\//, /^ios\//],
  macos: [...NO_PACKAGE, ...CORE_SOURCES, /^windows\//, /^ios\//],
  ios: [...NO_PACKAGE, /^windows\//, /^macos\//],
};

/** Whether each packaging proof must run for these changed paths. */
export function packagingScope(files) {
  return Object.fromEntries(Object.entries(UNRELATED).map(([platform, unrelated]) =>
    [platform, files.some((file) => !unrelated.some((pattern) => pattern.test(file)))]));
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  let scope = { windows: true, macos: true, ios: true };
  if (!process.argv.includes("--all")) {
    let input = "";
    for await (const chunk of process.stdin) input += chunk;
    scope = packagingScope(input.split(/\r?\n/).filter(Boolean));
  }
  for (const [platform, needed] of Object.entries(scope)) console.log(`${platform}=${needed}`);
}
