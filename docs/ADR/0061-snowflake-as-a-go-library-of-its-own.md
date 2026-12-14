# ADR 0061: Snowflake, as a Go library of its own

Date: 2026-12-14
Status: Proposed. Builds on
[ADR 0060](0060-tor-bridges-with-transports-in-the-process.md).

## Context

ADR 0060 put obfs4 and webtunnel into the core as Rust libraries. Reports
from Russia name Snowflake as the transport that holds up best there, and
some providers block the other two. Snowflake has no Rust client: the only
maintained one is the Tor Project's, in Go, on pion's WebRTC.

A phone starts no transport program, so the client has to run in the
process, and the process already hosts a Go runtime, Moss's.

## Decision

**Tor's own client, wrapped, in `mosh-snowflake/`.** A Go module of ours
imports the Tor Project's client library
(`snowflake/v2/client/lib`, pinned in `go.mod`) and goptlib, and exports one
function, `MoshSnowflake_Start`, which opens a SOCKS5 port on loopback and
gives its number. The accept loop reads a bridge line's settings from the
SOCKS arguments the way Tor's own `snowflake-client` does. arti uses the
port as a transport it did not start, like the two of ADR 0060.

**A library of its own, not a part of Moss.** It is built as
`moshsnowflake.dll` / `libmoshsnowflake.{so,dylib}` on desktops and as
`MoshSnowflake.framework` on iPhone, and opened with dlopen
(`transport/tor/obfuscation/snowflake.rs`). Moss is a dynamic library on
every platform too, a framework on iPhone, so the two Go runtimes never
share symbols. Moss's sources, its `go.mod` and its Go version (1.25.9)
stay as they are; the WebRTC stack and the AWS SDK that the client library
pulls stay out of Moss. Snowflake builds with the Go its own `go.mod`
names (1.26.10).

**Opened only when a saved bridge needs it.** The library is looked for
when a line is checked and loaded when Tor starts through a snowflake
bridge. A Go library cannot be unloaded, so it and its port then stay for
the life of the process; a connection ends when arti closes its side.
A build without the library refuses snowflake lines as "not part of this
build" and is otherwise unchanged.

**The port carries only Tor's connections.** `MoshSnowflake_Start` takes
the word of ADR 0060, the one this start of Tor adds to every bridge's
settings as `mosh-gate`, and the client refuses a request that does not
carry it, so another program on the device cannot make the app run a
rendezvous for it. The client reads the settings it knows and no other,
so the word goes no further.

**pion/dtls is held at a fixed release.** The client's own requirement
resolves to a release with published advisories, so `go.mod` names a later
one directly. The line goes when the client requires that release itself.

**The client's log is discarded.** It names brokers, proxies and addresses.

## Consequences

- Two Go runtimes run in one process once a snowflake bridge is used: more
  memory and threads, and two sets of Go signal handlers. The core's tests
  load both libraries in one process on Linux. It was not run on iOS,
  Android, macOS or Windows.
- The library adds about 20 MB to a build (Linux x86-64, stripped).
- Only the Windows bundle and the iPhone app carry the library so far. The
  macOS app, the Android app and Linux packages do not, and refuse
  snowflake lines until their packaging copies it.
- The Tor Project's Go 1.26 requirement is taken as it is. Moss is pinned
  below 1.26 for a memory corruption seen with 1.26.1 on Windows under
  heavy UDP; whether 1.26.10 is free of it was not tested, and WebRTC is
  UDP.
- A snowflake line names a broker, front domains and STUN servers. The
  broker is reached by domain fronting and learns the client's address, as
  with any Snowflake client.
- The client has no stop: backgrounding closes arti's connections, and a
  rendezvous that is under way then runs to its own timeout.
- Nothing here was run against the real broker: the tests cover the bridge
  settings, the port and the loading, not a connection to Tor.
