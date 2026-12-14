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
trusted in it and in every other chat that names its accounts, and "always
anonymous" is off. That one decision (`Policy::room_route`) drives the room's
frames, whether it is open on Moss, the node address its session shares and
the path its header shows. A chat that has to leave Moss because its contact
is untrusted in another chat moves the node, as untrusting it would.
A restart tells the policy every stored chat before it opens any room
(`RoutePolicy::note_counterparts`), so no chat is judged without its
siblings. A stored chat whose session does not come back is told from its
record, without a room, so its distrust still holds the contact back.
Anything else is Tor, all or nothing:
the room is never opened on Moss, and text, files and handshakes go through
Tor or wait in the outbox. A trusted room falls back to Tor, since trust is
one-sided. The account's own linked devices count as trusted in every room,
groups included, and are reached directly (MOSH-178). A frame to an account
goes the strictest way any chat naming it goes, and an account no chat
names, which is not an own device either, is a stranger reached only
through Tor. Call media to an
anonymous contact goes over Moss onion rendezvous instead (MOSH-179,
[ADR 0044](0044-native-call-media-over-moss.md)). Its signalling rides the
same Tor channel, and with it the Mosh+ tokens a paying side gives a peer
that holds none, so both legs of the call go through fast relays (MOSH-180,
[ADR 0047](0047-plus-production-periods-and-wallet-recovery.md)).
What the policy is told about a room's members and what it decides from it
(`RoutePolicy`), node addresses (`NodeAddressing`) and call packets
(`CallPackets`) are traits of their own beside `DmTransport`, reached through
`route_policy()`, `node_addressing()` and `call_packets()`. A transport
without one answers through methods on `dyn DmTransport`: it is never Tor
only, publishes a directed frame in the room, has no node to tell or move
and carries no call packets.

**The trusted room on Moss.** The invitation names the handshake's room
(its mesh id), and an in-person QR shows it to anyone who sees the screen.
So a connected chat meets elsewhere: the inviter draws a room secret with
the chat, seals it into the Welcome with a key exported from the epoch the
Welcome admits the joiner to, and hands it to linked devices with the chat
(`route.rs`, `transport/routed/chats.rs`). Until it connects, a side speaks
in the invited room and already hears in the secret one; once connected it
speaks only in the secret room and leaves the invited one after the 30 s
grace, so a frame racing the move still lands. During the grace it only
hears the invited room and no longer announces its node address there.
The grace only keeps a room still open from before the move: the stored
state says a chat settled, so after a restart (or a route that went
anonymous and back) it opens its secret room alone and never joins the
invited one, where its new node would be seen. A chat from a build before
this one has no secret and keeps meeting in the invited room until it gets
one over itself: once connected, the member with the lowest MLS signer key
draws a secret, saves it and offers it MLS-encrypted with each Hello,
speaking in the invited room while hearing the new one; a member that
takes the offer moves and confirms, which moves the offerer
(`room_offer.rs`). Crossing offers converge on a confirmed secret, then the
lower one. What stays observable: someone holding the invitation or a photo of the QR can wait in
the invited room and see both nodes there until the chat connects and the
grace ends (for a chat from an older build, until the offer is confirmed),
and a linked device that was revoked keeps the secret.

**Onion exchange.** The inviter's onion rides in the invite (an `onion=` query,
or a flag and 32 bytes in a compact invite); each side's rides in the
KeyPackage and Welcome envelopes. The first one a session learns is pinned.

**Every device is its own onion service** (MOSH-178). A linked device's
signed identity claim in a chat names its own .onion, and the claim is part
of the chat's membership, so both sides learn the onion of every device in
the chat. A frame to the counterpart goes to each of its devices at its own
onion; our own devices still reach each other directly. A claim without an
onion, from a build before this one, still verifies over the fields it
always signed, but a build before this one cannot verify a claim that
names an onion.

**When Tor runs** (MOSH-177). Not with the app: Tor starts the first time
something needs it, and a trusted-only installation never starts it. What
needs it: a room routed through Tor, a contact route (an address hosted or a
request sent), "always anonymous", and a trusted room whose counterpart has
not been heard over Moss for 30 s since it was described, or whose Moss
publish found no peer, as trust is one-sided and the other side may route
through Tor. A request through the wake tunnel, an anonymous wake or a
Mosh+ fast-token refill, holds Tor only until its connection ends, so a
trusted-only installation runs Tor just for that while. The onion addresses
are read from arti's keystore without the network, so an invitation carries
one while Tor is down.

A phone also has to allow it: Android while Mosh is on screen or a push's
wake window is open, and in the background while background waiting runs
(its service is up and the waiting choice is on) and some chat, group or
org needs Tor in either direction, as the route policy says at that moment
(`Policy::needs_tor`): one reached only over Tor, or a trusted one whose
counterpart has not been heard over Moss and may reach us only at our
onion; an iPhone while Mosh is on screen or a call has not
ended, as CallKit keeps the app running through it: one placed or answered
on screen, or one a VoIP push woke it for.
Leaving stops Tor, which closes its streams and services; coming back
starts it again from the warm state dirs with the same addresses, and
dials again every peer and route asked for before. An iPhone waits 30 s
after Mosh left the screen before it stops Tor (since 2026-12-14): a user
who switches apps for a moment used to come back to a Tor that had to
start anew each time, so a contact never reached the phone's onion service
while Mosh was open. iOS suspends the process a few seconds after it left
the screen, with Tor still up, and a timer does not run then; a return
after more than the 30 s therefore stops Tor and starts it anew, since its
circuits did not survive (`lib/src/platform/tor_foreground.dart`). A sleeping phone's first
frame may take 10 to 30 s. The other side redials a lost peer on a backoff
of up to a minute; an authenticated frame from a peer it has no path to ends
that wait, so the phone is reached again as soon as it is heard, not only
after it sent a message of its own. Desktops always allow it.

Until 2026-12-10 Android stopped Tor in the background with waiting on too.
An anonymous chat has no Moss path, so its messages did not arrive, and the
wake push that stood for them was dropped, because a phone whose Moss is
reachable shows no push (ADR 0055, "Connected phones"). Background waiting is
the user's choice to stay reachable, so Tor now runs for as long as it does
and a room needs it, at the battery cost of keeping the onion service's
circuits up. The core decides this from the route policy on every service
tick (`shared_runtime::wait_for_tor_rooms`), so trusting the last untrusted
contact lets Tor stop in the background within a second, and a new
untrusted chat keeps it. A phone whose rooms are all trusted and heard over
Moss, or that does not wait, still stops Tor on leaving, so its battery use
is unchanged. A hosted contact address alone does not keep Tor up: its
request push opens a wake window instead (ADR 0055).

Debug test runs set `MOSH_TEST_TOR=off` or `loopback`, so no harness
worker reaches the live Tor network. Real-process scenarios set
`MOSH_TEST_TOR=loopback`, since every chat's handshake needs onions between
their processes: the transport's network seam then hosts
each .onion on a loopback listener and names its port in a directory the
scenario's processes share (`MOSH_TEST_ONION_DIR`). Release builds neither
read the variable nor contain the stand-in. Only `mosh-core/tests/tor_dm.rs`
reaches the live network.

**Wakes.** A wake shows the wake service who asks. A chat's wake therefore
goes through Tor when the chat's route or its contact's route is Tor, a
message request's always does, and with "always anonymous" every wake does
(ADR 0056, "Waking an owner phone"). With "always anonymous" the phone's
own calls to the service, registering its push tokens, updating them and
joining or moving its request handle, go through the same Tor tunnel too, and
wait for Tor rather than go directly.

**Trust.** Stored per session, and shared by the account's linked devices as
a route choice in the address book (ADR 0056, "How the sync works"), as is
"always anonymous". The switch is a plain file read before the store opens;
only a missing file is off, and one that is there but unreadable reads as
on (`api/anonymity.rs`). A meeting in person trusts both sides: the opener whose
camera read the owner's QR starts trusted, and the owner once the user
compared a code, the way Signal and WhatsApp compare safety numbers. The QR
carries the contact link and a one-time secret the device drew when it
showed it (`contact_address/meeting.rs`); Copy never carries it. The secret
rides, signed, in the request. The request that brings it back first names
its opener on the owner's QR screen with a six-digit code made from the
secret, that request's id and key, and a value the owner's device draws on
receiving it and returns in its acknowledgement. The opener's request
screen shows the same code once that acknowledgement arrives, and nobody
can pick a request id whose code matches one they saw. Only "Код совпадает" makes the owner trust the chat and accepts
the request; "Не совпадает", closing the QR dialog, ten minutes passing or a
restart ends the secret, so it trusts nobody. A second request with the same
secret before the user chose spoils the meeting: nobody is trusted from it.
After a confirmation the secret is spent, and a later request with it is an
ordinary one. The invitation Accept mints names the request's opener from
the start, so the trusted chat is judged against every other chat with
that contact before its handshake. A trusted chat that names no account
yet (an invitation trusted before anyone redeemed it) is not direct: it
stays on Tor until the handshake names its counterpart. Whichever owner device accepts the confirmed request, the
trust follows as a route choice. A link that was typed, pasted, forwarded,
imported from an image, or opened from a photo of a QR leaves the owner
untrusted unless the user confirmed that very request's code, and so does a
message request, an inviter's side or an org. The chat menu changes it, and the
header shows the real path: "через Tor (бета)" or "напрямую, собеседник видит
IP". The path comes from the route policy (`anonymous` in the session,
group, org and channel snapshots), never from the screen's own guess: a
trusted contact named untrusted in another chat, or "always anonymous",
keeps the chat on Tor. A group's path is the route its sends take: a
group of trusted contacts that has no room name yet still reaches each
member's node one by one, so it says the members see the IP. A group's
header line ends with its path, and on a
phone too narrow for the line "напрямую, участники видят IP" stands alone
unless a rename note has to.

## Consequences

- The address was discoverable by account id until MOSH-178; see
  [ADR 0059](0059-the-node-id-rotates-and-only-room-members-learn-it.md).
- Moss cannot drop a registered connect target, so untrusting a contact closes
  its room at once, but an existing Moss session may live until restart.
- A linked device of a build before MOSH-178 names no onion in its claim, so
  an anonymous chat still cannot reach it; it fails closed.
- arti does not call onion services production-ready, so the mode is beta.
- Where the network blocks Tor, it is entered through bridges the user
  saved ([ADR 0060](0060-tor-bridges-with-transports-in-the-process.md)).
- Live Tor is covered by one network test (`mosh-core/tests/tor_dm.rs`), a
  DM, a contact route and an owner restart under a pending request.
- Once a trusted side heard its counterpart over Moss, it starts Tor for that
  room only after a failed Moss publish, so a counterpart that withdrew its
  trust may wait for that side's next restart or failed publish.
- A photo of the QR is worth no more than a link: whoever redeems it shows
  a code the person in front of the owner does not have. A user who confirms
  without comparing the codes trusts whoever redeemed first. The device that
  showed the QR has to be running when some owner device accepts, or the
  owner's side stays untrusted until the user trusts it in the chat menu.
- Group wakes go through Tor only with "always anonymous" until groups get a
  route of their own (MOSH-178).
- Accepted departures from the MOSH-179 call wording (both users agree
  before a direct call, "always anonymous" never asks, the node moves after
  a consented direct call) are recorded in
  [ADR 0044](0044-native-call-media-over-moss.md).
- Each fast relay keeps its own spent set, so a fast-relay token can be spent
  once at every fast relay rather than once overall. Accepted for now: all
  fast relays are Mosh's, and a shared set would tie them to one store.
