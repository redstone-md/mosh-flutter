# ADR 0060: Tor bridges, with their transports inside the process

Date: 2026-12-14
Status: Proposed. Builds on [ADR 0058](0058-anonymous-dms-over-tor.md).

## Context

Every chat with an untrusted contact goes over Tor (ADR 0058), and arti
entered the Tor network only through its public relays. Where a provider
blocks those, as in Russia, an anonymous chat never connects: a field test
with an iPhone there got no contact request, chat or group through.

Tor's answer is a bridge, an unlisted relay, reached through a pluggable
transport that hides the Tor handshake. The transports are programs Tor
starts: lyrebird (obfs4, webtunnel) and snowflake are Go. iOS starts no
program, and a second Go runtime cannot live in a process that already
hosts Moss's.

## Decision

**Bridges are the user's.** Settings, Connection, "Tor bridges" takes the
lines bridges.torproject.org hands out, one to a line. They are kept in
`<data>/tor/bridges.json`, a plain file read before the encrypted store
opens. No bridge ships with the app, and without a saved line nothing
changes. With any line saved arti is configured with bridges only, and a
file that cannot be read fails the start instead of entering Tor openly.
Saving replaces the file in one move and restarts a running Tor, one save
at a time.

**obfs4 and webtunnel are Rust libraries in the core.** The
`ptrs-gesher-obfs4` and `ptrs-gesher-webtunnel` crates (0.10.0, pinned)
speak the transports. arti reaches them as transports it did not start
(`proxy_addr`): `transport/tor/obfuscation.rs` listens on one loopback
SOCKS5 port per transport on the Tor engine's runtime, reads the bridge's
settings from the SOCKS username and password as the pt-spec lays them
out, and carries the connection to the bridge. The ports open only while
Tor runs with bridges and close with its runtime. The crates' own
transport manager (`ptrs-gesher-lyrebird`) is not used: it is a program's
main loop, with the only `unsafe` code of the family.

**A line for another transport is refused**, with its number, so a saved
line is always one Tor can use. Snowflake, the transport reported to hold
up best in Russia, has no Rust client; it is a library of its own
([ADR 0061](0061-snowflake-as-a-go-library-of-its-own.md)).

## Consequences

- The crates are young (about 200 downloads when they were added)
  and unaudited. Their source was read before they were added: no build
  scripts, no `unsafe` in the three crates used, no network use besides
  the bridge and, for webtunnel, DNS over HTTPS. The versions are pinned
  exactly, so an update is a reviewed change.
- A webtunnel bridge is named by a URL. Its host is resolved over DNS over
  HTTPS at Cloudflare, Quad9, Google and AdGuard by pinned addresses, and
  by the system resolver when all of them fail, so one of them or the
  provider learns the bridge's host name.
- `utls=` in a webtunnel line is ignored: the TLS handshake is rustls's,
  not a browser's, and a network that fingerprints it can tell.
- obfs4 pulls arti 0.48 crates beside the 0.49 ones, which grows the core.
- Any program on the device can connect to the loopback ports, so they
  carry a connection only for Tor: at each start a random word is made up
  and added to every bridge's settings (`mosh-gate`), arti sends it with
  each connection, and a request without it is turned away before
  anything is dialed. A bridge line whose settings, with the word, would
  not fit the 510 bytes SOCKS5 gives them is refused when it is saved.
- The transports are tested against an obfs4 server and a webtunnel
  endpoint on loopback. Nothing here was run against a real bridge or on a
  censored network.
- `webpki-roots` (CDLA-Permissive-2.0) is new to the license list.
