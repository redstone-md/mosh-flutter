# ADR 0056: contact address and message requests

Date: 2026-12-02
Status: Proposed (MOSH-159, spec MOSH-153). Open owner decisions are listed
at the end; slices MOSH-160 to MOSH-165 start after approval.
Builds on [ADR 0038](0038-authenticated-group-senders-and-dm-offers.md),
[ADR 0042](0042-durable-compact-dm-invitations.md) and the device metadata
channel of [ADR 0047](0047-plus-production-periods-and-wallet-recovery.md).

## Context

A personal chat starts only from a one-time invitation: one link admits one
counterpart, and a consumed link must be replaced. Signal, SimpleX, Tox and
Telegram give a user one permanent address. Mosh has no server, Moss keeps no
messages for an offline peer (`moss/docs/KNOWN_LIMITATIONS.md`), and an
invitation already carries its creator's Moss key. The address must therefore
work by rendezvous between online installations and end in the existing
targeted invitation flow.

The facts this ADR relies on were checked in source, not docs. Moss rooms are
arbitrary strings; without a PSK the room key and every topic derive from the
mesh id (`moss/internal/mesh/node_room.go`), and `MossNode::join_room` passes
no PSK. Peers find each other per topic through overlay provider records that
name the subscriber and its relay attachments. A record lives 90 s and is
refreshed while the node runs, also in waiting mode. Moss then prefers a direct
session between topic peers. A received frame carries only channel and
payload. The native DM owner already mints targeted invitations without UI
(`create_targeted_invite`, used by org offers), and runs on its own service
thread. An established DM sends its identity claim, the signed account roster
with every device's name and Moss id, as soon as the counterpart joins
(`publish_identity_claim`).

## Decision

### The address belongs to the account

The address state is a 32-byte random secret, a generation counter, the owner
name and a name revision. It is created lazily the first time the address is
shown and stored encrypted in the native store. A linked device first asks
its reachable siblings for the state and creates one only when none has it.
Everything else derives from the secret with HKDF-SHA256 (the OpenMLS provider
already linked):

- the address signing key, Ed25519, info `mosh-contact-sign-v1`;
- the sealing key pair, HPKE DHKEM-X25519/HKDF-SHA256/AES-128-GCM (the DM
  ciphersuite's HPKE), info `mosh-contact-seal-v1`;
- the route: mesh id `contact-<hex of SHA-256("mosh-contact-route-v1" ||
  address public key)[0..16]>`, request channel `contact-<route>-req`.

Ed25519 signatures are deterministic, so every device holding the same state
renders byte-identical links. The state travels to linked devices through the
roster-authenticated device metadata channel used by Mosh+ sync (ADR 0047):
new `NameMessage` variants with the same digest, page and saved handshake.
Merge order is generation, then the smaller SHA-256 of the secret, then name
revision, then the smaller SHA-256 of the name. Reset draws a new secret and
increments the generation; the old route is closed on every device that
learns the new state. A device that adopts another account discards the old
account's address, as Mosh+ rebinds.

### Link format

`mosh://contact/<base64url>`, unpadded canonical Base64URL like
`mosh://invite/` (ADR 0042):

| Bytes | Field |
| --- | --- |
| 1 | version `1` |
| 1 | flags, all bits reserved, must be `0` |
| 32 | address public key (Ed25519) |
| 32 | sealing public key (X25519) |
| 1 | name length `n`, 1 to 128 |
| n | owner name, UTF-8 |
| 64 | Ed25519 signature by the address key |

The signature covers every preceding byte through the existing length-prefixed
signing input with an empty organization, the route mesh id and the context
`contact-address-v1`, so these bytes cannot be read as an invitation or sender
proof. Parsing rejects another version, any flag, a length outside its range or
past the end, invalid UTF-8, trailing bytes, noncanonical encoding, URL query
or fragment, and a bad signature. A link is at most 259 bytes (361 characters).

The name is truncated to 128 bytes at a character boundary; 64 Cyrillic
characters fit. A rename re-signs the link with the same secret: the shown link
changes, older links keep routing and only show the old name. The generation is
not in the link because the keys already change with it. The route is derived
from the address key rather than carried, so it cannot disagree with it.

The link contains no installation Moss id, MLS key, wake address or account id.

### Flow

1. The opener checks the link, refuses its own account's address locally, and
   returns the existing chat when one already came from the same address key.
   Otherwise it saves an outgoing request (random 16-byte request id, one-time
   HPKE reply key pair, the link) and shows a chat with the name from the link.
2. It joins the route, subscribes to the request channel and to its reply
   channel `contact-<route>-reply-<hex of SHA-256("mosh-contact-reply-v1" ||
   request id)[0..16]>`, and publishes the request: HPKE-sealed to the sealing
   key with the address key as `info`, containing the request id, its Moss id,
   its display name, the reply public key and a signature by its Moss identity
   key over all of these, the address key and the context
   `contact-request-v1`. The frame is at most 2 KiB. It repeats from 2 s,
   doubling to 60 s, across restarts, until a reply arrives or the user deletes
   the chat. A refused publish without peers only reschedules.
3. Every owner installation holding the address listens on the request
   channel. In its service step it opens the seal, verifies the Moss proof,
   then checks the blocklist, the cached reply and the limits below.
4. If the request id is new and admitted, it creates a hidden invitation
   (the `create_pending_invite` lifecycle) and targets it at the opener's Moss
   id through `authenticated_owned_invite` (ADR 0038), using the name from the
   address state. The request id, opener Moss id, reply key and generation are
   saved on that session record in the same write. Address invitations never
   appear in the saved-invitation list.
5. The reply carries the request id and the compact targeted invitation,
   signed by the address key and HPKE-sealed to the reply key, on the reply
   channel. While that invitation lives, a repeated request id gets it again,
   sealed again; no second invitation is minted.
6. The opener verifies the address signature and that the invitation targets
   its own Moss id, then joins through the existing admission: targeted
   KeyPackage, cached Welcome, retries (ADR 0042). The first valid reply for a
   request id wins; later ones are ignored. After admission it leaves the
   route.
7. Several owner devices may answer one request. A device learns through
   device metadata that another device's invitation for the same request id was
   admitted and closes its own; otherwise unadmitted address invitations expire
   after 10 minutes, and a later repeat of the request mints a fresh one. The
   request stays on the device that was admitted until the owner accepts it;
   then the chat reaches the other owner devices through linked DM admission
   ([ADR 0030](0030-linked-desktop-dm-clients.md)).

Requests for an old generation never arrive, because the old route is closed.
The opener of a reset or blocked address therefore sees the same waiting
status as for an offline owner.

### Message request

A session minted by an address carries an optional encrypted `contact_request`
field on its existing record: request id, opener Moss id, reply key,
generation and a decision `pending | accepted`. It is set at mint time and
becomes visible as `pending` with the first admission. Invitations created by
hand never get the field, so they are never requests. Deletion removes the
record; no `deleted` value is stored on a chat that no longer exists. The
session snapshot gains `message_request: bool`.

While a chat is `pending`, its owner installation:

- reads and stores incoming text; the composer is replaced by Accept, Delete
  and Block;
- drops incoming call offers without ringing and without a decline frame;
- sends no read receipts and no typing;
- announces no wake address and no notification preview keys, so a stranger
  cannot wake the phone or put text on the lock screen (ADR 0055);
- shares no Mosh+ proofs and starts no automatic attachment or preview
  download;
- sends no identity claim and admits no sibling device, so the opener learns
  neither the account roster nor the other devices' names;
- keeps handshake, keepalive and delivery acknowledgements, which the opener's
  retry budget needs.

The notification for a request says only "Новый запрос на переписку".
MOSH-161 must show that a two-member DM delivers text both ways while the
owner's identity claim is withheld; old two-party sessions without claims are
the precedent (ADR 0030).

Accept sets `accepted` and starts the gated work. Delete closes the session and
the room and removes the chat for good; the opener may send a new request
later. Block does the same and adds the opener's Moss id and admitted MLS
signer to the account blocklist. Requests and admissions from blocked
identities are dropped without an answer. Facts and decisions travel through
device metadata: admitted request ids (kept 72 hours), accepted request ids,
deletion tombstones (kept 30 days) and the blocklist (at most 1000 entries,
oldest dropped first). The opener is never
told whether a request is pending, deleted or blocked.

### Limits

Each owner installation enforces, per address:

- **One live chat per opener Moss id.** A request from a Moss id that already
  has a minted, pending or accepted address chat is not answered. A new Moss id
  is cheap, so this mainly stops accidental duplicates.
- **Pending cap of 20.** Minted-but-unadmitted invitations and `pending`
  chats count together. Each one holds a Moss room, MLS state and a session
  record, and 20 is a list a person can review. At the cap new requests are
  not answered and nothing old is evicted; one becomes free when the owner
  accepts or deletes a request, or an unadmitted invitation expires.
  Unadmitted invitations live 10 minutes: an honest opener is online when it
  asks and is admitted within seconds. With the mint rate below, at most
  5 + 10 unadmitted invitations exist at once, so invisible invitations alone
  can never fill the cap and lock the owner out.
- **Mint rate.** A token bucket of 5, refilled by one token a minute. Minting
  costs key generation, a synced write and a room; the bucket admits a short
  burst and then about one new request a minute. Requests over the rate are
  dropped; the opener's repeats are served later.
- **Opening budget.** At most 32 request frames are opened per service step;
  the rest are dropped, so a flood cannot stall the step that also serves the
  owner's chats.

Counters use the service step's clock, so tests drive them through
`drain_inbound_at`. There is no proof-of-work. Reset is the remedy for a flood
of requests.

### Disclosure

The link reveals the owner name and the address keys. The accepted trade-off
of one-time invitations remains: once the chat exists, the opener learns the
Moss id of the owner installation that answered, because the invitation
carries it.

Moss topic rendezvous discloses more, without any Mosh frame being sent:

- Any link holder can look up the Moss ids, relay attachments and online state
  of every owner installation listening on the route (`findChannelPeers`).
  Joining the topic mesh usually yields a direct session, which exposes the
  installation's IP address (`dialKnownPeer`, `tryDirectUpgrade`).
- An automatic answer shows that an owner device is online.
- Pending openers on one address receive each other's sealed requests, whose
  Moss envelopes carry the sender's Moss id (`makePublishEnvelope`).

Replies use a per-request channel, so other link holders see no answer
traffic, and openers leave the route once answered. Withholding the identity
claim keeps the account roster and device names private until Accept, but the
listening installations' Moss ids stay visible through rendezvous. Hiding them
and the owner's presence needs a Moss change or the mailbox of MOSH-158; this
ADR does not claim it. See open decisions 1 and 2.

### Storage and bridge

The request state is an optional field on `PersistedSession`; no migration.
The address state, blocklist, tombstones, accepted request ids and the
opener's outgoing requests have no chat record to live on. They go in one new
encrypted rows table, `contact_address`, owned by a small native address module
with its own lock. The DM runtime may take that lock while holding its own;
the address module never calls into the DM or device-link owners. See open
decision 4.

Bridge commands are additive: get address, reset address, open address,
accept, delete and block request. The snapshot gains `message_request`;
bindings are regenerated with `flutter_rust_bridge_codegen generate`.
Flutter recognizes `mosh://contact/` beside `mosh://invite/` in deep links,
paste and join detection, and only for routing; the native parser verifies the
signature. The QR shows the same string the Copy button copies.

## Consequences

- One shareable link per account. Reset costs no contacts: chats are ordinary
  DMs with their own rooms and keys.
- An answer needs an online owner device. Until MOSH-158, an opener waits
  until the owner and opener are online together.
- The address listener costs one Moss room per device and one per pending
  outgoing request on the opener's side.
- A pending request is visible only on the owner device that answered it.
  Other devices see the chat after Accept.
- Two linked devices that create an address while unable to reach each other
  each get one; the merge keeps one and the other link stops admitting new
  openers, even if it was already shared.
- Older builds cannot open a contact link. Older linked devices ignore the new
  metadata variants and keep working.

## Implementation limits

New modules stay below 400 lines. Existing runtime, session and persistence
type and constructor exceptions from ADRs 0019, 0026, 0030, 0038 and 0042
remain; this change adds only integration fields and calls to those files.
Native scenario tests may exceed 50 lines where setup, the attack or limit,
and the legitimate control belong to one case, as in ADRs 0038 and 0042.

## Open decisions for the owner

1. **Owner presence, Moss ids and IP (story 30).** Story 30 cannot hold on Moss
   topic rendezvous (see Disclosure). Recommended: accept it for this version
   and track a Moss change separately, such as a per-room rendezvous identity
   or subscribing without provider records. A second in-process Moss node with
   a throwaway identity would have to disarm the process-global keystore (see
   commit 3a2b8c4e) and would still reveal presence and IP. If story 30 must
   hold, the slices wait for the Moss change.
2. **Openers see each other (story 18).** Pending openers on one address learn
   each other's Moss ids and timing. Chats stay independent. Recommended:
   accept, with openers leaving the route once answered.
3. **Pending requests on one device (stories 7 and 28, MOSH-165).** Withholding
   the identity claim keeps a request on the device that answered it until
   Accept. Recommended over showing it everywhere, which would send the
   account roster with device names and Moss ids to every stranger who opens
   the link.
4. **New table `contact_address`.** Needed for state without a chat record.
   The alternative is extra keys in an existing table, which mixes owners.
5. **In-app QR scanning.** No invitation has an in-app scan path today; a
   system camera opens `mosh://` links through the registered scheme. The
   device-link scanner (`DeviceQrScanner`, `decodeDeviceQr`) can be reused
   without a new dependency if in-app scanning is wanted.

Smaller departures from the MOSH-153 wording, decided here:

- No stored `deleted` state: Delete removes the record, and linked devices
  learn it from a tombstone.
- The generation is not in the link and the route is derived from the address
  key; the opener deduplicates by address key, which changes with every reset.
- The one-chat-per-Moss-id limit also covers accepted chats, not only pending
  ones.
