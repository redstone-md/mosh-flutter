# ADR 0056: contact address and message requests

Date: 2026-12-02
Status: Accepted (MOSH-159, spec MOSH-153). Owner decisions of 2026-12-02 are
included. Requests travel over Tor since MOSH-177 ("Routes over Tor"); the
Moss anonymous rooms of MOSH-166 below are history.
Builds on [ADR 0030](0030-linked-desktop-dm-clients.md),
[ADR 0038](0038-authenticated-group-senders-and-dm-offers.md),
[ADR 0042](0042-durable-compact-dm-invitations.md) and the device metadata
channel of [ADR 0047](0047-plus-production-periods-and-wallet-recovery.md).

## Context

A personal chat starts only from a one-time invitation: one link admits one
counterpart, and a consumed link must be replaced. Signal, SimpleX, Tox and
Telegram give a user one permanent address. Mosh has no server, and Moss keeps
no messages for an offline peer (`moss/docs/KNOWN_LIMITATIONS.md`).

The facts below were checked in source, not docs:

- **Rooms and discovery.** Moss rooms are arbitrary strings. Without a PSK, the
  room key and every topic derive from the mesh id.
- **Today's rooms disclose their participants.** Peers find each other per
  topic through overlay records that name the participant's stable Moss id and
  relay attachments. Topic peers then prefer direct sessions, and gossip
  envelopes carry the sender's key. A link holder could therefore see every
  owner installation, its presence and its IP, and openers would see each
  other.
- **The identity claim.** An established DM sends the signed account roster,
  with every device's name and Moss id, as soon as the counterpart joins
  (`publish_identity_claim`).
- **Headless invitations.** The native DM owner already mints targeted
  invitations without UI (`create_targeted_invite`, used by org offers), on its
  own service thread.

Moss therefore gains anonymous rooms first (MOSH-166, redstone-md/moss).

- **Hosting and joining.** A host listens under a throwaway identity and
  publishes only a record signed by a host key. A guest talks only to hosts
  whose record verifies under the host public key.
- **API.** `Moss_HostAnonymousRoom(h, room, psk, len, seed[32])` and
  `Moss_JoinAnonymousRoom(h, room, psk, len, pub[32])`. Subscribe, publish,
  unsubscribe, leave and the message callback work unchanged on these rooms.
- **No direct sessions or forwarding.** Neither side opens a direct session.
  Both are sinks, so one guest never receives another guest's traffic.
- **Older libraries.** They lack the two symbols, and Mosh treats that as
  "contact address unavailable".

## Decision

### The address belongs to the account

The address state is a 32-byte random secret, a generation counter, the owner
name and a name revision. It is created lazily the first time the address is
shown. A linked device first asks its reachable siblings for the state and
creates one only when none has it.

Everything else derives from the secret with HKDF-SHA256 (the OpenMLS provider
already linked):

- the address signing key, Ed25519, info `mosh-contact-sign-v1`;
- the sealing key pair, HPKE DHKEM-X25519/HKDF-SHA256/AES-128-GCM (the DM
  ciphersuite's HPKE), info `mosh-contact-seal-v1`;
- one host key per installation, Ed25519: HKDF-Expand of the root that
  info `mosh-contact-host-v2` yields, with the installation's account id as
  info. It is the identity key of that installation's onion service for the
  address ("Routes over Tor");
- the route: room `contact-<hex of SHA-256("mosh-contact-route-v1" || address
  public key)[0..16]>`, request channel `contact-<route>-req`.

Ed25519 signatures are deterministic, so every device holding the same state
and roster renders byte-identical links.

The state travels to linked devices through the roster-authenticated device
metadata channel used by Mosh+ sync (ADR 0047): new `NameMessage` variants with
the same digest, page and saved handshake. When two states differ, the merge
compares, in order:

1. the higher generation;
2. the smaller SHA-256 of the secret;
3. the higher name revision;
4. the smaller SHA-256 of the name.

Reset draws a new secret and increments the generation. A device that adopts
another account discards the old account's address, as Mosh+ rebinds.

How the sync works (MOSH-165):

- **One book per installation.** The DM runtime and the device-link runtime
  share one address book per store, behind its own lock. Each takes it while
  holding its own lock; the book calls neither.
- **Pages.** A page carries keyed rows in this order: admitted facts, the
  blocklist, route choices, past addresses, requests with their texts,
  tombstones, retired secrets and the state. A request's texts are split into chunks of about 8 KiB, and a page
  stays below 16 KiB. Equal digests mean equal rows: texts are kept in send
  order, a request keeps its earliest receive time, expired tombstones are
  left out, and the account binding is not sent.
- **Generations are named by their address key,** not by the counter. Two
  devices that reset at once hold two secrets of one generation until they
  merge. A request records the address it came through, and a losing state is
  kept as retired while it still has requests. The address key of every
  earlier generation, a losing state's included, is kept for good as a past
  address, so the account still recognises any of its old links as its own.
- **A merge only adds facts.** The DM runtime's service step settles requests
  a sibling decided, because only it holds the invitations Accept minted. It
  removes tombstoned and blocked requests with the invitation this device
  minted. It retires a request admitted through another device's invitation
  and withdraws this device's own one.
- **Accept.** Each device keeps the invitation it minted. A device that has
  none takes a sibling's and mints no second one, unless a withdrawal or
  Delete of a request that held it cancelled it.
- **The first show on a linked device.** While no sibling has answered a
  pull, the address reports `syncing` for up to 10 s instead of creating a
  state. The card asks again every 2 s.
- **The name.** Only a change of this installation's own display name
  re-signs the link, so linked devices with different local names show the
  same link.
- **Route choices** (MOSH-178). Which chats are trusted with the direct path
  and the "always anonymous" switch ([ADR 0058](0058-anonymous-dms-over-tor.md))
  are rows of the book, so every device of the account follows a choice made
  on one. The later choice wins; at the same millisecond the anonymous one
  does, so a race never opens the direct path. The DM runtime takes a trust
  choice in its service step, and the device-link service loop takes the
  switch after each step, outside its lock.
- **Old builds.** They fail to read the new variants and drop the packet.

### Link format

`mosh://contact/<base64url>`, unpadded canonical Base64URL like
`mosh://invite/` (ADR 0042):

| Bytes | Field |
| --- | --- |
| 1 | version `2` |
| 1 | flags: bit 0 marks the request wake handle; the other bits are reserved and must be `0` |
| 32 | address public key (Ed25519) |
| 32 | sealing public key (X25519) |
| 1 | host count `h`, 1 to 16 |
| 32·h | host public keys (Ed25519), one per installation, ordered by account id |
| 32 | request wake handle, only with flag bit 0 ("Waking an owner phone") |
| 1 | name length `n`, 1 to 128 |
| n | owner name, UTF-8 |
| 64 | Ed25519 signature by the address key |

The signature covers every preceding byte through the existing length-prefixed
signing input with an empty organization, the route and the context
`contact-address-v1`, so these bytes cannot be read as an invitation or sender
proof. Parsing rejects:

- another version, or any flag but bit 0;
- a length outside its range or past the end;
- invalid UTF-8 or trailing bytes;
- noncanonical encoding, a URL query or a fragment;
- a bad signature.

A link of one installation is at most 324 bytes (447 characters); each more
installation adds 32 bytes, so an account of 16 is at most 804 bytes. A link
without the wake flag still opens. Version 1 links, which named one .onion
every device shared, are refused: no build hosts that .onion any more. A
request or withdrawal saved with one is dropped when the book loads.

- **The name.** It is truncated to 128 bytes at a character boundary, so 64
  Cyrillic characters fit. A rename re-signs the link with the same secret: the
  shown link changes, while older links keep routing and only show the old name.
- **What is left out.** The generation is not in the link, because every key
  changes with it. The route is derived from the address key rather than
  carried, so the two cannot disagree. The host keys are separate from the
  address key, so Tor's keystore never holds a key that signs links.
- **The roster.** The link names the .onion of every installation the roster
  lists, so it changes when a device is linked or revoked. A link shown
  before reaches only the devices it names; an installation never linked
  names only its own.
- **What the link does not contain:** an installation Moss id, an MLS key, a
  device's wake address or an account id. The host keys reveal how many
  installations the account has, not which. Its request wake handle belongs to
  the address, not to a device.

### Before Accept: a request, not a chat

Nothing outside the contact route happens before the owner accepts: no
invitation, no DM, no MLS group.

- **Owner installations.** Every installation of the account hosts the route
  as an onion service of its own, under its host key, and takes its request
  channel there. The opener dials every .onion the link names, so a request
  reaches each owner device that is online, and the book sync carries it to
  the others. Any of them can Accept, one that never held the opener's
  stream included: the opener keeps every stream open and takes the
  invitation from whichever device answers.
- **Opening a link.** The opener checks the link and refuses its own account's
  address locally. It returns the existing chat or request when one already
  came from the same address key.
- **Starting a request.** Otherwise the opener saves an outgoing request: a
  random 16-byte request id, a one-time HPKE reply key pair, a one-time Ed25519
  request key, the link and the texts it writes. It dials the route and listens
  only on its reply channel,
  `contact-<route>-reply-<hex of SHA-256("mosh-contact-reply-v1" || request
  id)[0..16]>`. It publishes on the request channel without subscribing to
  it, so a frame on that channel never reaches another opener.
- **Frames.** Every frame is HPKE-sealed to the sealing key, with the address
  key as `info`, and signed by the request key.
  - The first frame, the request, carries the request id, the opener's Moss id,
    display name, reply public key and request key, and a signature by the
    opener's Moss identity key over these, the address key and the context
    `contact-request-v1`.
  - Later frames carry the request id and one text, with its message id and
    timestamp.
  - A withdrawal carries the request frame's fields again, proof included,
    so an owner device that never held the request can check that its
    opener sent it. An owner device that holds the request checks the
    signature against the request key it stored, so only the opener can
    withdraw it.
- **Owner acknowledgement.** Any owner host that stores a frame or applies a
  withdrawal answers with a small acknowledgement of its message id
  (`request`, `withdraw` or the text's). The acknowledgement is signed by the
  address key and sealed to the reply key, on the reply channel. It tells the
  opener only that some owner device is online.
- **Repeats.** The opener repeats every unacknowledged frame from 2 s, doubling
  to 60 s, across restarts, until it is acknowledged or the user deletes the
  request. A deleted request is withdrawn the same way: the opener keeps a
  withdrawal record and repeats the withdrawal until an owner device
  acknowledges it or 30 days pass, the length of a Delete tombstone, and then
  leaves the route. Withdrawals owed on a route go before a new request to
  the same address. A publish refused for lack of peers only reschedules. After each
  join of the route, including the rejoin after a restart, the request frame
  is repeated as well until an owner device answers, so an owner that
  accepted meanwhile learns at once that the opener is back.
- **On the owner's devices.** Hosts store the request and its texts in the
  `contact_address` table and sync them to the account's other devices through
  device metadata. The request appears on every owner device. Because no DM
  exists yet, no device sends an identity claim.

Before Accept the request is text only. Calls, read receipts, typing, wake
announcements, attachments and Mosh+ proofs do not exist yet, because they all
need a DM. The owner's notification says only "Новый запрос на переписку",
on Android in the background too, where background delivery raises it once
per request.

### Accept turns the request into a chat

1. On Accept, the accepting device mints a hidden invitation (the
   `create_pending_invite` lifecycle) targeted at the opener's proven Moss id
   through `authenticated_owned_invite` (ADR 0038).
2. It saves the invitation on the request record, which moves from `pending`
   to `accepting`.
3. It sends the invitation, signed by the address key and sealed to the reply
   key, on the reply channel. It repeats the invitation in answer to any
   repeated frame of that request, and keeps it until admission or Delete.
4. The opener verifies the address signature and that the invitation targets
   its own Moss id. It joins through the existing admission: targeted
   KeyPackage, cached Welcome and retries (ADR 0042). The first valid
   invitation for a request id wins; later ones are ignored.
5. After admission both sides import the request's texts into the new chat with
   their original ids, authors and timestamps. The opener's texts stay
   attributed because the admitted counterpart's Moss id is the one the request
   key was bound to.
6. The opener leaves the route. The owner's request record retires and becomes
   an accepted fact in the table and in device metadata; a late copy of one of
   its frames is ignored. The chat reaches the owner's other
   devices through linked DM admission (ADR 0030).

Two owner devices may accept at once. The opener admits the first invitation,
and the other device closes its own invitation when device metadata reports
the request admitted.

### Request states

Owner side, one record per request id:

| From | Event | To |
| --- | --- | --- |
| none | valid request admitted by the limits | `pending` |
| `pending` | Accept | `accepting` (invitation minted and saved) |
| `accepting` | the opener is admitted | retired; the chat exists, texts imported |
| `pending`, `accepting` | Delete | removed, tombstone |
| `pending`, `accepting` | Block | removed, tombstone, opener on the blocklist |
| `pending`, `accepting` | a new request from the same opener | replaced, tombstone; an Accept carries over unless a withdrawal or Delete cancelled it |
| `pending`, `accepting` | the opener withdraws it | removed, tombstone; its alert and minted invitation are dropped |
| replaced | the opener withdraws it | its tombstone lasts as a withdrawal's; an Accept the newer request took over is cancelled, its invitation withdrawn, and the newer request is `pending` again |
| none | the opener withdraws it | tombstone, so a linked device that holds the request drops it after sync; only where a new request from the opener would be taken (current address, not blocked, room, a bucket token) |
| retired | the opener withdraws it | ignored; the chat stays |

Opener side, one outgoing request per address key:

| From | Event | To |
| --- | --- | --- |
| none | open the link | `sending` |
| `sending` | any frame acknowledged | `delivered` |
| `sending`, `delivered` | valid invitation | `joining` (ADR 0042 accept, texts imported, route left); the request names the chat |
| `joining` | the app opened the chat and dismissed the request | retired |
| `joining` | a restart before the first Welcome loses the chat | `joining`: the request keeps the invitation and the MLS material of the join until the Welcome saves the chat, so the join goes on with the same KeyPackage, which the owner answers with the Welcome it kept |
| `joining` | what the request kept does not restore | `delivered`; the route is joined again, and an owner still waiting for the opener sends the invitation again |
| `joining` | the user deletes it | removed |
| `sending`, `delivered` | the user deletes it | withdrawing: the withdrawal is repeated until acknowledged or 30 days pass |
| withdrawing | the withdrawal acknowledged or expired | removed; the route is left unless another request or withdrawal there needs it |

Every withdrawal is owed on its own: an opener may withdraw, ask again and
withdraw again while the owner is offline, and both withdrawals reach it.
A withdrawal always cancels an Accept, and a request made after a
withdrawal is a fresh `pending` one, whether or not the owner was offline
in between. The withdrawal goes before the new request, so an owner that
hears both closes the withdrawn request and its invitation first. An owner
that hears the new request first, because the withdrawal was lost or a
linked device's pages brought the request before the tombstone, lets it
take the Accept over. The Accept records every request that held it, up to
16, so a withdrawal of any of them still cancels it whenever it arrives: no
device sends that invitation again or takes it from a sibling, the service
step withdraws it, and the newer request waits for a new Accept.

The opener's request outlives the join until the app dismisses it after
opening the chat, so the app, which polls, can always open the chat the
request became. Listing requests changes nothing: frames are taken in and
requests settled by the DM runtime's service step, so a read whose result
the app drops loses nothing.

Further rules for the owner side:

- **Delete.** Deleting closes a minted invitation and leaves a tombstone of
  the request id: its frames are dropped unacknowledged for 30 days, so the
  opener's repeats do not bring it back. The opener keeps repeating with the
  60 s backoff until it withdraws the request. It may then send a new
  request, with a new id.
- **Withdrawal.** The opener's withdrawal does what Delete does, on every
  owner device that hears it, and its tombstone and the removed request
  reach the others through device metadata. A request that already became a
  chat stays one. Older builds fail to read the withdrawal frame and drop it,
  so on them the request stays until the owner deletes it.
- **Block.** Blocking does what Delete does and adds the opener's Moss id to
  the account blocklist; later requests from a blocked Moss id are dropped
  unacknowledged. After Accept, Block on the chat lists the counterpart's
  Moss id and MLS signer and closes the chat; each linked device closes its copy once the blocklist reaches it. A personal chat's menu offers
  it once the counterpart's Moss id is known, after the same kind of
  confirmation as Delete.
- **What the opener is told.** Nothing. The opener never learns whether a
  request is pending, deleted or blocked; it sees "Запрос отправлен, дойдёт,
  когда {имя} будет в сети" until acknowledged, then "Запрос доставлен". A
  withdrawal is acknowledged only where asking again would be too: never
  for a blocked opener, and for a request the device does not hold only
  when it would take a new request from that opener now. Its
  acknowledgement therefore tells nothing a new request would not.

Device metadata carries the address state, pending requests with their texts,
Accept, admitted facts, past addresses, tombstones (30 days, a replacement's 24 h) and the
blocklist (at most 1000 entries, the oldest dropped first). An Accept learned from a sibling does
not mint a second invitation.

### Reset

Reset hosts the new route at once. A retired generation keeps its room only
while it still has `pending` or `accepting` requests: it answers those request
ids and ignores new ones. The old link therefore admits no one new, chats
continue, and requests already received can still be accepted. The opener of a
reset address sees the same waiting status as for an offline owner. The
account keeps the 32-byte address key of every earlier generation, so opening
one of its own old links is refused as its own address, however long ago the
reset was.

A revoked device keeps the address secret, and links shown before its removal
name its .onion, so it can still host the address there and read new
requests sent through those links until the account resets. The address is
permanent, so a removal never resets it on its own: removing a device offers
the reset as an explicit choice when there is an address (`has_contact_address`
asks without creating one), and the new generation's link names no .onion the
removed device can host and seals to keys it does not hold.

### Limits

These are account limits; each device enforces them on what it stores:

| Limit | Value | When it is reached |
| --- | --- | --- |
| Pending requests (`pending` + `accepting`) | 50 | New requests are neither stored nor acknowledged, and nothing is evicted. The opener's repeats are served once the owner accepts or deletes one. |
| Requests per opener Moss id and address | 1 | A new request id from the same proven Moss id replaces the undecided one, as when an opener on a build that does not send withdrawals drops its request and asks again. A withdrawal that reaches the owner closes the old request first, so a request made after it replaces nothing. A `pending` one goes with its texts; an `accepting` one passes its Accept on, and the invitation, which admits only that Moss id, goes to the new reply key. The old id leaves a tombstone that lasts 24 h, since it only has to outlive late copies of its frames; with the bucket's one new request a minute that bounds them to about 1,440. Delete and Block tombstones last 30 days. A replacement takes a bucket token but no pending slot. |
| Texts per request before Accept | 10, each at most 2,000 bytes of UTF-8 | The owner drops the rest unacknowledged. The opener's composer enforces the same limit. |
| Request frame size | 4 KiB | The frame is dropped. The opener refuses a text whose frame would be larger, such as one made mostly of characters JSON escapes. The signature and body are sealed as raw bytes, so any other text at 2,000 bytes fits. |
| New requests stored per device | a bucket of 5, refilled one per minute | The request is dropped; its repeats are served later. A withdrawal of a request the device does not hold takes a token too, since its tombstone is stored and synced; without one it goes unacknowledged and its repeats are served later. |
| Withdrawal repeats | 30 days, the length of a Delete tombstone | The opener drops the withdrawal and leaves the route. An owner device that comes back later still lists the request until the owner deletes it. |
| Frames opened per service step | 32 | The rest are dropped, so a flood cannot stall the step that serves the owner's chats. |
| Installations a link names (`MAX_HOSTS`) | 16 | An account with more installations gets no link until it unlinks some, since the roster itself has no cap. An opener refuses a link naming more as unsupported. Each host is a 32-byte key, so a full link stays near 800 bytes before encoding, which one QR still holds. |

Requests that arrive from a linked device pass the same storage checks: the
pending cap, one request per opener and address, and the text limits. Two
devices that filled up apart may then hold different requests until one of
them is decided; they pull from each other again only once either side
changed. A page request names the requester's digest, and it is asked
again until its page arrives, so a sibling learns of a change even when
the saved digest sent after the pull is lost. When an opener asked again while one device was offline, each
device may have stored one of its two requests. After they sync, the DM
runtime's service step applies the intake rule: the newer request by
receive time, then id, stays, an Accept carries over unless a withdrawal
or Delete cancelled it, and the older id gets a tombstone. Every device judges the synced records alike. The bucket and
the per-step frame count apply only to opener frames.

A request now costs only a record, not a room or MLS state, so the cap can be
higher than a list of live invitations. The worst case is 50 × 10 × 2 KB,
about 1 MB stored and synced. Counters use the service step's clock, so tests
drive them through `drain_inbound_at`. There is no proof-of-work. Reset remains
the remedy for a flood.

### Disclosure

**What the link reveals:** the owner name and the address, sealing and host
public keys, and the request wake handle. That handle lets a link holder wake
the owner's Android phones and alert their iPhones within the wake service's
limits; the wake service, Google and Apple learn when they are woken, as for
any wake.

**Before Accept:**

- **To the owner.** The owner's devices learn the opener's Moss id, which the
  opener proves.
- **To link holders.** Link holders see whether each of the address's onion
  services answers, and so when each owner device is online. They see neither the
  devices' Moss ids nor their IPs.
- **Acknowledgements.** An acknowledgement reveals only that some owner device
  is online.
- **Between openers.** Openers do not see each other.
- **Tor.** Neither side's IP leaves Tor. Only the request wake reaches a
  server, the wake service, and it goes through Tor too ("Waking an owner
  phone").

**After Accept,** the opener learns the accepting installation's Moss id from
the invitation, and the chat has the exposure of any DM, as with one-time
invitations.

**No forward secrecy before Accept.** Texts are sealed to a static key. Anyone
who later obtains the address secret from an owner device can open recorded
frames of that generation. Reset rotates every key; MLS protects the chat from
Accept on.

### Storage and bridge

The new encrypted rows table `contact_address`, approved by the owner, holds:

- the address state;
- the blocklist and tombstones;
- pending requests with their texts and minted invitation ids;
- the opener's outgoing requests with their texts, and its withdrawals
  without them.

A small native address module owns the table, with its own lock.

- **Locking.** The DM runtime takes that lock while holding its own; the
  address module never calls into the DM or device-link owners.
- **Routing.** The DM runtime claims the `contact-` channels in the inbox and
  handles them in its service step, where Accept also mints.

**Bridge commands** are additive:

- get and reset the address;
- open an address;
- send a text in an outgoing request;
- list requests;
- dismiss a sent request once the app opened the chat it became;
- accept, delete and block a request;
- in the wake bridge, the request wake secret, the rotations of replaced
  addresses' handles still to be sent and their acknowledgement; a `WakeRequest` names its `kind`,
  `request` among them, and a request wake names no chat ("Waking an owner
  phone").

Request snapshots appear in the personal chat list, flagged as an incoming or
an outgoing request. Bindings are regenerated with
`flutter_rust_bridge_codegen generate`.

**Links in Flutter.** Flutter recognizes `mosh://contact/` beside
`mosh://invite/` in deep links, paste, join detection and the in-app QR
scanner. Flutter only routes; the native parser verifies the signature.

### Routes over Tor

MOSH-177, owner decision of 2026-12-04. Requests no longer travel through
Moss anonymous rooms on pinned cores; that path and the pinned MossSpore core
are gone, with no compatibility, as nobody used them yet.

- **The link names one .onion per installation** (MOSH-178). Each host key
  is the identity key of an onion service, so its public half in the link is
  that installation's .onion for the address. Two devices publishing one
  onion service would replace each other's descriptor, so only one of them
  could be reached; each installation is therefore its own service, as in
  chats ([ADR 0058](0058-anonymous-dms-over-tor.md)). The service is named
  after the route in arti's keystore, which never holds the address key that
  signs links.
- **Opening.** The opener dials every .onion on port 443 and keeps one
  stream per installation of the route. Its first frame names the reply channels it listens on, which
  must be the route's; then it writes its sealed frames. The owner takes only
  frames on the request channel and answers on the same stream, only on a
  channel that stream listens on, so openers never see each other's frames.
  Frames are the length-prefixed frames of the DM stream (ADR 0058). A
  dropped stream is dialled again from 2 s, doubling to 60 s, while the
  route is joined. Request frames wait in an inbox of their own, at most 128,
  so a flood on a public address cannot crowd out the chats.
- **Reset** moves the address to a new .onion. Once the old generation has no
  `pending` or `accepting` request left, its service stops and its keys and
  service state are deleted, so nothing can host the old .onion again.
- **Tor starts on demand.** Hosting or joining a route starts Tor
  ([ADR 0058](0058-anonymous-dms-over-tor.md), "When Tor runs"). An address
  on a transport without Tor is unavailable; one-time invitations still work.

**QR codes.** The QR shows the same string the Copy button copies. In-app
scanning reuses `DeviceQrScanner` on Android and iOS: the `camera` plugin
already brings its AVFoundation implementation, so iOS needs no new
dependency or native code (MOSH-167). Desktops read a QR image instead. A
system camera also opens the link through the registered `mosh` scheme.

### Waking an owner phone

MOSH-169. A fully closed Android Mosh is woken through FCM
([ADR 0055](0055-android-wakes-through-fcm.md)). An iPhone is only alerted
(MOSH-170): iOS gives a closed app no process to take the request with, so
the owner opens Mosh to receive it.
Devices announce their wake addresses only inside a DM, and an opener has
none. The link therefore
carries a wake handle of the address itself:

- **The request wake.** The address secret yields a request wake secret
  through HKDF-SHA256, info `mosh-contact-wake-v1`. Its handle is
  `SHA-256("mosh-wake-request-v1" || base64url(secret))`, which the link
  carries under flag bit 0 and the wake service names in base64url. Every
  device holding the address derives the same pair, so linked devices render
  the same link. The handle reveals neither the secret nor any device's own
  wake handle. Someone holding the link cannot link the request handle to
  the wake handles announced in DMs; the wake service's operator can, as a
  phone's device record holds both.
- **Joining.** A registered phone joins the handle at its wake
  service with the request secret and its own device secret
  ([mosh-wake](../../mosh-wake/README.md), "Request wakes"). Only the
  account's devices can join, every phone of the account joins the one
  handle, and a phone is under one handle at a time. The phone joins again
  when the address changes or its registration is replaced. It never leaves
  on its own: a phone whose runtime cannot read the address yet, or that has
  no address yet, stays where it is. Desktops do not join.
- **Waking.** An opener whose request no owner device has acknowledged asks
  its build's wake service for a request wake 15 s after it joins the route,
  then after 2 minutes, doubling to an hour. The backoff is saved with the
  outgoing request, so a rejoin or a restart goes on where it was, and is
  dropped once an owner device acknowledges. Each wake restarts the frame
  repeats from 2 s, so the woken phone receives them within seconds. The
  push says only `request`. The service fans it out to the phones under the
  handle, at most once in 2 minutes and 10 times an hour per handle, so a
  public link cannot drain a battery, and three times an hour per caller
  address and handle, so one link holder cannot spend the wakes real
  openers need. An opener's wakes at 15 s, 2 and 6 minutes fit that share;
  its 14 and 30 minute ones may be refused, and the next hour's go out.
- **Through Tor.** The opener sends the wake through Tor (MOSH-177), so the
  wake service learns no opener's address. The caller address it counts is
  then a Tor exit: openers who share an exit share its three wakes an hour,
  and one who changes circuits escapes that share. The limits per handle
  still hold. A wake taken while Tor still starts waits for it in the core,
  and one Tor cannot carry is refused, never sent directly. The app's HTTP
  client sends it through a loopback tunnel the core opens to the build's
  wake service, so TLS stays between the app and the service.
- **The woken phone.** It starts background execution for 90 s, as a call
  push does for 45 s. The DM runtime hosts the route, stores the request, and
  background delivery raises "Новый запрос на переписку" once. A phone on
  which Mosh is already connected ignores the push.
- **The alerted iPhone.** It shows the same words from the push itself, as
  one notification that each later wake of the address replaces; the push
  does not start Mosh, so a Mosh in the background raises no second one.
  Opening Mosh hosts the route and the opener's repeats bring the request,
  if the opener's app still runs. Until the mailbox (MOSH-158) an opener
  that has since closed Mosh leaves the alert with nothing behind it.
- **Reset.** Adopting a new address, by a local reset or from a linked
  device, queues the replaced request secret on this device until the wake
  service rotates its handle onto the new address's. Any device with a wake
  service sends the rotation with both secrets, and the service moves the
  old handle's phones to the new handle and refuses the old one from then
  on. The old link therefore wakes no phone, and a phone that is closed and
  has not learned of the reset is woken by the new link. A device with
  linked devices sends its rotations once one of them has answered since it
  started, or after 10 s if none does, so they follow the address state
  merged with theirs, and a merge that brings a replaced address back
  cancels that address's rotation. Merges rank addresses so a replaced one does not come back;
  should one come back after its rotation was sent, the merge queues the
  rotation back onto it. The service remembers which handle each retired
  one was rotated into and revives a retired handle only from that one, so
  the phones move back and the restored link wakes them again; any other
  rotation onto a retired handle is refused and stays queued until the
  address changes. A rotation from a handle that is already retired is a
  repeat and changes nothing. Until some device with a wake service rotates, the old
  link still wakes the phones and the new one none, and a phone that still
  holds only the old secret is refused until it syncs the new address.
- **Old links.** A link without the flag opens and works as before, and its
  opener wakes nobody.

## Consequences

- One shareable link per account. Reset costs no contacts: chats are ordinary
  DMs with their own rooms and keys.
- A request reaches the owner while an owner device is online and the
  opener's app runs. An owner Android phone with Google Play services is
  woken for it and an iPhone is alerted to open Mosh; F-Droid builds and
  desktops are neither. Until MOSH-158
  there is no mailbox.
- Builds of 0.31.0 reject links that carry the request wake handle, because
  they refuse any flag.
- Every owner device hosts one onion service per address, two while a reset
  generation still has undecided requests. Each opener keeps one Tor stream
  per pending request. Linked devices host the same .onion, so their service
  descriptors replace each other and a request reaches one of them at a
  time; device metadata brings it to the others.
- Two linked devices that create an address while unable to reach each other
  each get one. The merge keeps one, and the other link stops admitting new
  openers, even if it was already shared.
- Without Tor the address is unavailable; one-time invitations keep
  working.
- Older builds cannot open a contact link. Older linked devices ignore the new
  metadata variants and keep working. An older owner build drops a
  withdrawal it cannot read, so a request withdrawn to it stays listed there
  until Delete; the tombstone a newer sibling leaves still removes it.

## Departures from the MOSH-153 wording

- No invitation is minted before Accept, and there is no `deleted` state: a
  request is a record until Accept, and Delete removes it with a tombstone.
- The gates on calls, receipts and typing are replaced by their absence before
  Accept.
- The generation is not in the link, the route is derived from the address
  key, and the link carries a separate host key.
- The opener deduplicates by address key, which changes with every reset.

## Implementation limits

New modules stay below 400 lines. Existing runtime, session and persistence
type and constructor exceptions from ADRs 0019, 0026, 0030, 0038 and 0042
remain; this change adds only integration fields and calls to those files.
Native scenario tests may exceed 50 lines where setup, the attack or limit,
and the legitimate control belong to one case, as in ADRs 0038 and 0042.
