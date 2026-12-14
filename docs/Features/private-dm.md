# Private DM (slice one)

Feature doc for the slice-one private-DM flow under the Flutter + Rust bridge.
Scope: invite create -> paste -> accept -> send ->
snapshot poll. Reference: [ADR 0013](../ADR/0013-fork-topology-and-temporary-fake-gateway.md),
[Architecture](../Architecture.md).

Invite setup uses `BridgeFacade`; conversation actions and polls use `Gateway`
through `RealBridgeGateway`. Both call real `mosh_core` via
`flutter_rust_bridge`. Widget tests use `ScriptableBridge` and
`ScriptableGateway` from `test/support/`, sharing conversation state. See
[ADR 0025](../ADR/0025-the-gateway-is-the-conversation-seam.md).

## Invite -> send (Real path)

```mermaid
sequenceDiagram
    autonumber
    participant Alice as Alice (Dart UI)
    participant BF as BridgeFacade
    participant GW as Gateway / RealBridgeGateway
    participant Api as Rust bridge API
    participant Bob as Bob (Dart UI)

    Alice->>BF: createPendingInvite(StartSessionRequest)
    BF->>Api: private_dm::create_pending_invite(request)
    Api-->>BF: InviteCreated { inviteUri, fingerprint }
    BF-->>Alice: InviteCreated
    Note over Alice: share invite URI out-of-band
    Bob->>Bob: detect compact or legacy mosh://invite via invite_uri.dart
    Note over Bob: invite_detection.dart watches clipboard
    Bob->>BF: acceptInvite(AcceptInviteRequest)
    BF->>Api: private_dm::accept_invite(request)
    Api-->>BF: SessionSnapshot { fingerprint }
    BF-->>Bob: SessionSnapshot
    Note over Bob: native parser verifies invitation signatures<br/>fingerprint readable from the conversation's details
    Bob->>GW: send(DmTarget(sessionId), body)
    GW->>Api: conversation::send(BridgeConversationRef { Dm, session_id }, body)
    Api-->>GW: () — delivery state arrives in the next poll
    GW-->>Bob: done
    Bob->>GW: poll(DmTarget(sessionId)) via activeSessionProvider.family
    GW->>Api: poll_session(session_id)
    Api-->>GW: SessionSnapshot { messages[] }
    GW-->>Bob: SessionSnapshot
    Note over Bob: message appears in snapshot
```

Creating or replacing a personal invitation does not add a recent chat. Open
chat saves that decision explicitly; validated first-counterpart admission also
exposes it. Saved unopened invitations survive navigation and restart. The
waiting creator's header offers Copy and Replace until native admission consumes
the invitation. See [invitations](invitations.md) and [ADR 0042](../ADR/0042-durable-compact-dm-invitations.md).

## What the chat header says

The snapshot carries a three-value state the runtime only moves on evidence
from the other side (ADR 0026). The header, the rail badge, the title-bar pill
and the diagnostics card all render it through `dm_state.dart`.

```mermaid
stateDiagram-v2
    [*] --> pending: invite created or accepted
    pending --> handshaking: contact's KeyPackage or Welcome arrives
    handshaking --> connected: authenticated frame from the contact (Hello, message, ack)
    connected --> handshaking: no authenticated contact frame for 25 s
```

| state | header | rail badge |
|---|---|---|
| `pending` | Waiting for your contact | Waiting for your contact |
| `handshaking` | Contact is offline | Contact is offline |
| `connected` | Connected, direct / relayed / through the mesh | Connected |

## A text on its way out

A text is at most 4096 characters in every conversation kind
(`conversation::MAX_TEXT_CHARS`, read by Dart through `max_text_chars`).
Characters, not bytes: channel and group sends and their history validation
used to cap a body at 4096 bytes, which held Cyrillic to about 2048
characters. The composer shows how many are left once 200 remain, counting the
trimmed draft as it will be sent, and keeps Send off above the limit. Each
runtime refuses a longer text before filing it (`BodyTooLarge`), and the bridge
reports it as `PayloadTooLarge`, "too large to send". Retry refuses a longer
DM text an older build filed; one it already sent still resends, since received
DMs take any length. Even at four bytes a character the encrypted
envelope stays far under the 64 KiB network limit.

A DM text first persists its admission as `Pending`. Refused admission returns
`Persistence`, settles `Failed`, and does not publish. Accepted admission becomes
`Queued`. The runtime's tick sends queued texts oldest first while
the contact is reachable; a transport refusal leaves the text queued. A refusal
while no path to the contact is known parks the queue: the tick skips it until a
path appears or an authenticated frame arrives from the contact, so an offline
contact costs one attempt and one `outbox` warning, not one per tick. A local
failure, such as a store write, is retried on the next tick instead. A run of
failures logs only its first. The row shows a
clock while queued, one tick once the transport took it, two once the contact
acknowledged it. See [ADR 0037](../ADR/0037-conversation-write-acceptance.md).

```mermaid
sequenceDiagram
    participant UI as Dart UI
    participant RT as DM runtime
    participant T as DmTransport
    participant Peer
    UI->>RT: send(body)
    RT->>RT: message + attempt rows as Pending (one transaction)
    RT->>RT: accepted admission becomes Queued
    loop every tick while the contact is reachable
        RT->>RT: encrypt oldest queued at the current epoch
        RT->>T: publish
        alt accepted
            T-->>RT: ok → Sent
        else refused
            T-->>RT: no peers → stays Queued, pass stops
            RT->>RT: no known path → park until a path or a frame from the contact
        end
    end
    Peer-->>RT: DeliveryAck → Delivered
```

## The fingerprint

The DM fingerprint is the **creator's** fingerprint: Alice's runtime
derives it from her key (`create_invite`), the invite carries it, and
Bob's session stores the invite's value — so both sides read the same
string. Because both sides see the same value, there is nothing to
"confirm": a local confirm flag would gate nothing and lie about
having verified anything. The old confirm pill, its dead full-screen
confirm page and the confirmed/unverified subtitle are gone.

What remains is read-only:

- Private chats and groups are always end-to-end encrypted, so the bar at
  the top of a conversation does not say so beside every name. It names the
  exception: a public channel's line says it is not encrypted.
- The conversation's details hold one **End-to-end encrypted** row. It is
  there once the fingerprint is known, and a public channel has none.
- Pressing it opens one shared **dialog**: the 4-emoji fingerprint
  (Telegram's 333-emoji pool, deterministic from the fingerprint
  string — `fingerprint_emoji.dart`), the hex string, and a hint to
  compare the emoji over a call or in person. Groups show the same
  dialog fed `creator_fingerprint`, with a "compare with the creator"
  hint.

```mermaid
flowchart LR
    Snap["SessionSnapshot.fingerprint<br/>(creator's, same on both sides)"]
    Row["End-to-end encrypted row in the details<br/>(renders when non-empty)"]
    Dialog["Dialog: emoji quartet + hex + hint"]
    Compare["Both sides read the<br/>same emoji out-of-band"]
    Snap --> Row --> Dialog --> Compare
```

A swapped invite shows up here: the two sides' emoji differ, and no
local state ever marked anything "verified".

## Slice-one boundaries

- Poll-based, no streams. `api::private_dm` exposes no `StreamSink` in slice
  one (the React frontend polled on `AUTO_POLL_MS`); the Dart DM screen
  re-polls via `activeSessionProvider.family`.
- The fingerprint surface is read-only (the row + dialog above); the
  runtime has no confirm-fingerprint call, and the UI keeps no
  confirmed-fingerprint state.
- `invite_uri.dart` parses legacy query links and recognises a compact
  `mosh://invite/<base64url>` link by its envelope only; the native codec
  reads the compact layout (ADR 0042). Manual
  paste only, no OS deep-link association (ADR 0015).
- Sessions list and per-session snapshot come from the DM entry of
  `conversationListProvider` and `activeSessionProvider.family`; both consume
  `gatewayProvider`, never a concrete `Gateway` (ADR 0013).

## Linked desktops

After QR linking, the existing desktop privately offers its DM to the approved
desktop. The new desktop creates its own MLS keys. An existing authorized
client adds it to the same MLS group. The contact accepts that admission,
then both desktops receive new text in the same conversation. The invite,
contact name and fingerprint stay the same.

```mermaid
flowchart LR
    Pair[Approved QR link] --> Offer[Private DM offer]
    Offer --> Keys[New desktop creates its own MLS keys]
    Keys --> Add[Existing client authorizes MLS admission]
    Add --> Contact[Contact accepts the next epoch]
    Contact --> Text[New text reaches both desktops]
    Text --> Reply[Either desktop can reply]
```

Texts sent on one desktop also appear on its linked desktop, with the same
message id and author. Each installation stores its own MLS state and keeps
working after restart. The linked desktop can exchange text with the contact
while the original is off. A receipt from a sibling stops retries to that
device. Only a receipt from the contact marks the text delivered.

After admission, the linked desktop automatically imports available text
history from the authorizing desktop. Original message ids, authors and send
times stay intact. Each installation encrypts its own imported history with
its local storage key. Interrupted transfers resume after reconnect or restart;
repeated batches and concurrent live text appear once. A waiting notice asks
the user to bring the source online, and an importing notice disappears only
after durable completion. See [ADR 0031](../ADR/0031-linked-desktop-dm-history.md)
for the semantic record format, authorization and replay protocol.

When an admitted desktop returns after being offline, it automatically
recovers missing text from an available participant, including the contact
while its original desktop is off. Missed Add and Remove epochs are applied in
order to that desktop's own MLS state before recovery completes. Receipts
settle delivery attempts without erasing text or epoch evidence needed by an
offline installation. A replacement source resumes through a new manifest;
retries, restart and concurrent live text preserve one copy of each message.
If every holder is unavailable, the conversation waits and resumes when one
returns. See [ADR 0032](../ADR/0032-dm-offline-recovery.md).

Retained epoch evidence includes the original author's signed admission time.
Recovery can apply a package that has since expired if it was valid at that
time. Signature, group, epoch and maximum lifetime checks still apply. Normal
admission uses the current clock. Older evidence with no authenticated time
cannot establish historical validity after expiry.

Joining requires the new installation and an existing
client of the other user to durably accept the new epoch. Device
association is visible to the participants. Network traffic anonymity is not
part of this feature. See [ADR 0030](../ADR/0030-linked-desktop-dm-clients.md)
for authorization, persistence and test details.

Remove another linked installation in Settings, Devices. The author saves a
signed roster removal and a real MLS Remove for that exact installation.
Pending persists while any remaining participant has not acknowledged saving
its removal epoch. Applied requires all those acknowledgements. A participant
that is offline can still use its old epoch until it receives the removal;
the screen does not promise instant global revocation.

After honest participants accept the removal epoch, the old leaf cannot
decrypt their new ciphertext. Removed clients cannot send, obtain a current
Welcome or request fresh history/recovery, even with an older valid roster.
Their already received history remains readable, with the composer disabled.
The original desktop and contact keep the same DM and can continue messaging.
An honest offline survivor recovers retained Add and Remove evidence in order
from another authorized holder, even when the original author is offline.

Fresh access requires a new QR and human code approval for the same user,
then an independent MLS join. It preserves old local history; a fresh roster
entry cannot renew the removed MLS leaf. Old QR, admission and roster replay
cannot skip those steps. See [ADR 0033](../ADR/0033-dm-device-revocation.md).

The real-process tests in `mosh-core/tests/multi_device_dm_flow.rs` use three
independent installations with real Moss, OpenMLS and encrypted stores. They
prove admission, sender-device sync, simultaneous sends, the original being
off, restart and automatic discovery through public bridge calls. The companion
`mosh-core/tests/dm_controls/` flow checks real contact typing and read receipts,
then proves sibling activity cannot make an offline contact appear online.
The `mosh-core/tests/dm_history/` flows prove pre-link semantic history,
interruption, live text during import, restart and large UTF-8 text transfer.
The `mosh-core/tests/dm_recovery/` flows prove offline recovery, source switching,
unavailable holders and ordered missed epochs with real independent clients.
The `mosh-core/tests/dm_revocation/` flows prove durable pending/applied states,
surviving messaging, old-client decryption and sync refusal, restart, ordered
Add/Remove recovery and fresh reauthorization without erasing old history.
Run
`node scripts/moss-test.mjs --test multi_device_dm_flow`.
This uses a real local tracker and isolated Moss network in debug builds.
For a live public-network probe, run
`cargo test --manifest-path mosh-core/Cargo.toml --test multi_device_dm_flow`.

## Single-device proof

The Real path is proven end-to-end by
`integration_test/slice_one_test.dart` against a real `mosh_core.dll`:
`appDiagnostics`, `nativeRuntimeStatus`, `listSessions`, and `createInvite`
all run through `BridgeFacade`. Conversation actions and polls run through
`RealBridgeGateway`. See ADR 0025.
