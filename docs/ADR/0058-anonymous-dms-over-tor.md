# ADR 0058: a contact the user has not trusted is reached only through Tor

Date: 2026-12-04
Status: Accepted (MOSH-175, spec MOSH-173). Builds on
[ADR 0026](0026-one-node-a-transport-seam-and-a-dm-outbox.md) and
[ADR 0057](0057-account-id-is-not-the-node-id.md).

## Context

A direct Moss connection shows each side the other's IP address. A contact
met through a link or a message request should not learn it, while a contact
met in person may get the faster direct path. The DM runtime already sends
everything through one `DmTransport` (ADR 0026) and names counterparts by
account, not by node (ADR 0057), so a second transport can sit beside Moss.

## Decision

**Tor transport.** Every installation embeds arti (rustls with aws-lc-rs,
bundled sqlite) and hosts one onion service, its state under
`<data>/tor`, so its .onion stays across launches. `TorDmTransport`
dials a counterpart's .onion on port 443 and carries length-prefixed frames
over the stream in both directions. Only DM session channels are accepted
from it. It owns its tokio runtime and never blocks the runtime lock.

**Route policy.** `RoutedDmTransport` wraps Moss and Tor. Sessions describe
their counterpart before every outbound frame: the accounts behind it, its
onion, and whether it is trusted. A room is direct only if the contact is
trusted and "always anonymous" is off. Anything else is Tor, all or nothing:
the room is never opened on Moss, and text, files and handshakes go through
Tor or wait in the outbox. A trusted room falls back to Tor, since trust is
one-sided. Accounts no conversation names (own devices) stay direct. Calls to
an anonymous contact are refused until MOSH-179.

**Onion exchange.** The inviter's onion rides in the invite (an `onion=` query,
or a flag and 32 bytes in a compact invite); each side's rides in the
KeyPackage and Welcome envelopes. The first one a session learns is pinned.

**Trust.** Stored per session. A contact whose link was read with the camera
starts trusted; one from a typed, pasted or image link, a message request, an
inviter's side or an org starts untrusted. The chat menu changes it, and the
header shows the real path: "через Tor (бета)" or "напрямую, собеседник видит
IP".

## Consequences

- The address was discoverable by account id until MOSH-178; see
  [ADR 0059](0059-the-node-id-rotates-and-only-room-members-learn-it.md).
- Moss cannot drop a registered connect target, so untrusting a contact closes
  its room at once, but an existing Moss session may live until restart.
- Onions of a counterpart's linked devices are not carried; those devices
  fail closed (no direct path, no Tor path).
- arti does not call onion services production-ready, so the mode is beta.
- Live Tor is covered by one network test (`mosh-core/tests/tor_dm.rs`).
