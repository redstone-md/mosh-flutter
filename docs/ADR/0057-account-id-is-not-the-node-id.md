# ADR 0057: an account id names who someone is, the node id only where they are

Date: 2026-12-04
Status: Accepted (MOSH-174, spec MOSH-173). Supersedes
[ADR 0004](0004-org-credential-identity-is-moss-peer-id.md). Builds on
[ADR 0026](0026-one-node-a-transport-seam-and-a-dm-outbox.md).

## Context

ADR 0004 made the Moss peer id the durable identity of an org member, down to
the MLS credential. Every other feature followed: DMs, calls, contact
requests, device linking and groups all named the counterpart by the public
key of its Moss node, and dialled that same string.

Anonymity (MOSH-173) needs the two apart. A Tor transport (MOSH-175) reaches a
counterpart by an onion address, not a node id, and a rotating node id
(MOSH-178) changes the network address while the person stays the same. As
long as one string means both, either change rewrites every feature.

## Decision

**Identity.** An installation's *account id* is the lowercase hex public key
of its identity signing key. It lives in the MLS layer: in org contexts it is
the MLS `BasicCredential` identity (as ADR 0004 required of the peer id), and
signed envelopes, DM `Hello`, KeyPackage and Welcome control frames, contact
requests, org rosters and device descriptors name people by it. In Rust it is
the `AccountId` newtype (`mosh-core/src/account_id.rs`); serialized it is the
bare string.

**Address.** The Moss node id is a network address and nothing else. It may
change, and no feature compares, stores or displays it as a person.

**One lookup.** Resolving an account to how to reach it happens in the
transport, in one place per transport. Every `DmTransport` method that names
a peer takes an `AccountId`; `reach` and `reach_in` report how that account
is reached; `local_account` names this installation. Inbound call packets are
filed under the sender's account before the runtime sees them. For Moss the
lookup is `transport/moss/route.rs` (`node_of`, `account_of`), which the
device-link stream and the diagnostics probe reuse. The in-memory test net
puts every account on a node id of its own, so the DM, call and device suites
fail if a session dials or reads a node id directly.

**Today they are equal.** The identity key is still the Moss node key, so
`node_of` is the identity and the wire is unchanged. MOSH-178 replaces the
body of the lookup, MOSH-175 adds a transport behind the same seam. (Since
[ADR 0059](0059-the-node-id-rotates-and-only-room-members-learn-it.md) the
account key is its own and the lookup reads an address book.)

**Frozen wire names.** Signed and persisted fields keep their names and only
their Rust names change: `moss_peer_id` (DM control frames, org rosters, org
`Hello`, device descriptors), `peer_moss_id` (stored DM sessions),
`target_peer_id` (org offers), `from_peer_id` and `peer_id` (stored org offers
and DM links), the `moss` invite query key, `peer_id` in signed envelopes and
the history `*_moss_key` fields. Renaming them would break signatures and
stored data for no gain. Bridge fields are not stored, so Dart reads them
under account names (`accountId`, `peerAccountId`, `memberAccountIds`).

**Inbound claims.** Moss reports who sent a packet by node id. Where a
feature compares that with a verified account (directed group history), it
first resolves the node through the same lookup.

## Consequences

- Features name accounts; only transports know node ids. A new transport or
  a rotating node id changes the lookup, not the features.
- Envelopes, invites and KeyPackages are still signed with the node key,
  which is the identity key only by construction. MOSH-178 has to move the
  identity key off the node key, after which the node key signs nothing that
  names a person.
- An account id belongs to one installation. Linked devices of one Mosh user
  each have their own; the Mosh user id still groups them (ADR 0030). Mosh+
  and the contact address use "account" for the Mosh user; the glossary keeps
  the two apart.
- Non-org sessions still use per-conversation MLS identities; unifying them
  on the account id remains a separate decision, as in ADR 0004.
