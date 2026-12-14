#!/usr/bin/env node
// Builds the Snowflake transport for iPhone (ios/arm64) as
// snowflake-runtime/ios/MoshSnowflake.framework. macOS only: it needs
// Xcode's iPhoneOS SDK.
//
// As scripts/moss-prepare-ios.mjs: Go builds only a static archive for iOS,
// which is linked into a dynamic framework that mosh-core opens with
// dlopen. Moss and Snowflake are two frameworks, so each keeps its own Go
// runtime and neither sees the other's symbols.
//
// scripts/ios-embed-frameworks.sh runs this from the Runner target's build phase.
import { spawnSync } from "node:child_process";
import { mkdir, rm } from "node:fs/promises";
import path from "node:path";
import process from "node:process";
import { frameworkInstallName, MIN_IOS, writeFramework } from "./support/ios-framework.mjs";
import { buildArgs, GO_TOOLCHAIN, SNOWFLAKE_DIR } from "./support/snowflake.mjs";

const NAME = "MoshSnowflake";
const OUTPUT_DIR = path.resolve("snowflake-runtime", "ios");
const ARCHIVE_PATH = path.join(OUTPUT_DIR, "libmoshsnowflake.a");

try {
  await mkdir(OUTPUT_DIR, { recursive: true });
  const sdk = run("xcrun", ["--sdk", "iphoneos", "--show-sdk-path"]).trim();
  const clang = run("xcrun", ["--sdk", "iphoneos", "--find", "clang"]).trim();
  const target = ["-isysroot", sdk, "-arch", "arm64", `-miphoneos-version-min=${MIN_IOS}`];

  buildArchive([clang, ...target].map(quoted).join(" "));
  console.log(`snowflake.ios.runtime=${await linkFramework(clang, target)}`);
} catch (error) {
  console.error(`snowflake-prepare-ios: ${error.message}`);
  process.exitCode = 1;
}

// Go splits CC like a shell does, so a path with a space in it, such as an
// Xcode named "Xcode beta.app", has to be quoted to stay one argument.
function quoted(argument) {
  return /[\s"'\\]/.test(argument) ? `"${argument.replace(/(["\\])/g, "\\$1")}"` : argument;
}

function buildArchive(cc) {
  run("go", buildArgs("c-archive", ARCHIVE_PATH), {
    cwd: SNOWFLAKE_DIR,
    env: {
      ...process.env,
      // Only the iPhoneOS flags: host cgo flags from the caller or a stored
      // `go env -w` would point the cross-build at macOS inputs.
      GOENV: "off",
      CGO_CFLAGS: "",
      CGO_CPPFLAGS: "",
      CGO_CXXFLAGS: "",
      CGO_LDFLAGS: "",
      GOTOOLCHAIN: GO_TOOLCHAIN,
      GOOS: "ios",
      GOARCH: "arm64",
      CGO_ENABLED: "1",
      CC: cc,
    },
  });
}

// -all_load keeps the exported MoshSnowflake_Start, which nothing in the
// framework references. The Go runtime uses CoreFoundation and Security
// (certificates) and libresolv (DNS).
async function linkFramework(clang, target) {
  const library = path.join(OUTPUT_DIR, NAME);
  run(clang, [
    ...target,
    "-dynamiclib",
    "-install_name",
    frameworkInstallName(NAME),
    "-Wl,-all_load",
    ARCHIVE_PATH,
    "-framework",
    "CoreFoundation",
    "-framework",
    "Security",
    "-lresolv",
    "-o",
    library,
  ]);
  await rm(ARCHIVE_PATH, { force: true });
  await rm(path.join(OUTPUT_DIR, "libmoshsnowflake.h"), { force: true });
  return writeFramework({ directory: OUTPUT_DIR, name: NAME, bundleId: "app.mosh.snowflake", library });
}

function run(command, args, options = {}) {
  const result = spawnSync(command, args, { stdio: ["ignore", "pipe", "inherit"], encoding: "utf8", ...options });
  if (result.status !== 0) {
    throw new Error(`${command} ${args[0]} failed with status ${result.status ?? 1}`);
  }
  return result.stdout;
}
