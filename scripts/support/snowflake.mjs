// What the Snowflake builds share: the Go module and its toolchain.
import path from "node:path";

/** The Go wrapper around Tor's Snowflake client (docs/ADR/0061). */
export const SNOWFLAKE_DIR = path.resolve("mosh-snowflake");

// The Snowflake library's own go.mod asks for this Go. Moss stays on
// go1.25.9 (scripts/moss-prepare.mjs): the two are separate libraries, each
// with the runtime it was tested on.
export const GO_TOOLCHAIN = "go1.26.10";

/** `go build` arguments for the library in `mode`, written to `output`. */
export const buildArgs = (mode, output) => [
  "build",
  "-trimpath",
  "-ldflags=-s -w",
  `-buildmode=${mode}`,
  "-o",
  output,
  ".",
];
