#!/usr/bin/env node
// Builds the Snowflake transport for the desktop this runs on, into
// snowflake-runtime/, where mosh-core looks for it in a checkout
// (transport/tor/obfuscation/snowflake.rs). Without the library the app
// runs as before and refuses snowflake bridge lines.
import { spawnSync } from "node:child_process";
import { mkdir, rm } from "node:fs/promises";
import path from "node:path";
import process from "node:process";
import { buildArgs, GO_TOOLCHAIN, SNOWFLAKE_DIR } from "./support/snowflake.mjs";

const TARGET_DIR = path.resolve("snowflake-runtime");
const NAMES = { win32: "moshsnowflake.dll", darwin: "libmoshsnowflake.dylib" };
const OUTPUT_NAME = NAMES[process.platform] ?? "libmoshsnowflake.so";
const OUTPUT_PATH = path.join(TARGET_DIR, OUTPUT_NAME);

// As scripts/moss-prepare.mjs: a Mac app ships both architectures.
const DARWIN_SLICES = [
  { goarch: "arm64", clangArch: "arm64" },
  { goarch: "amd64", clangArch: "x86_64" },
];

try {
  await mkdir(TARGET_DIR, { recursive: true });
  if (process.platform === "darwin" && process.env.MOSH_MACOS_UNIVERSAL !== "false") {
    await buildUniversal();
  } else {
    build(OUTPUT_PATH);
  }
  // c-shared writes a header beside the library; nothing here reads it.
  await rm(OUTPUT_PATH.replace(/\.[^.]+$/, ".h"), { force: true });
  console.log(`snowflake.runtime=${OUTPUT_PATH}`);
} catch (error) {
  console.error(`snowflake-prepare: ${error.message}`);
  process.exitCode = 1;
}

function build(output, extraEnv = {}) {
  run("go", buildArgs("c-shared", output), {
    cwd: SNOWFLAKE_DIR,
    env: { ...process.env, GOTOOLCHAIN: GO_TOOLCHAIN, ...extraEnv },
  });
}

async function buildUniversal() {
  const sliceDir = path.join(TARGET_DIR, ".universal-tmp");
  await mkdir(sliceDir, { recursive: true });
  try {
    const slices = DARWIN_SLICES.map((slice) => {
      const output = path.join(sliceDir, `${slice.goarch}.dylib`);
      // An explicit GOARCH turns cgo off by default, and c-shared needs it.
      build(output, { GOARCH: slice.goarch, CGO_ENABLED: "1", CC: `clang -arch ${slice.clangArch}` });
      return output;
    });
    run("lipo", ["-create", "-output", OUTPUT_PATH, ...slices]);
  } finally {
    await rm(sliceDir, { recursive: true, force: true });
  }
  // lipo leaves the library unsigned, which Apple Silicon will not load.
  run("codesign", ["--force", "--sign", "-", OUTPUT_PATH]);
}

function run(command, args, options = {}) {
  const result = spawnSync(command, args, { stdio: "inherit", ...options });
  if (result.status !== 0) {
    throw new Error(`${command} ${args[0]} failed with status ${result.status ?? 1}`);
  }
}
