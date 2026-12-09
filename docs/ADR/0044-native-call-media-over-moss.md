# ADR 0044: native call media over Moss

Date: 2026-10-08
Status: Accepted. The call window this record mentions was replaced by the main
window in [ADR 0052](0052-desktop-calls-in-the-main-window.md).

2026-10-20: Android ARM64 adopts this same engine/protocol. A pinned WebRTC source
patch enables the native injectable factory on Android and selects the platform
audio module; Camera2/JNI adapts capture behind the existing bounded frame seam.
Desktop uses Cubeb and its helper process as before. This does not add a second
network stack or claim background/killed-app incoming-call support.

2026-11-07 (MOSH-76): the engine is libwebrtc through LiveKit's bindings
(`mosh-media/webrtc`, MOSH-70) on every platform, with DTLS-SRTP
([ADR 0051](0051-dtls-srtp-with-mls-authenticated-fingerprints.md)). RingRTC
and the Dart voice pipeline (Opus frames sealed in Dart, `record` capture and
CPAL playback) are deleted; the boundary and frame IPC below are unchanged.

2026-11-10: [ADR 0052](0052-desktop-calls-in-the-main-window.md) moves desktop
presentation into the main window and feeds video to a native texture from Rust.
MOSH-101 removed the child-window process and frame IPC described below.

2026-12-04 (MOSH-179): a call with a contact that gets no direct path
([ADR 0058](0058-anonymous-dms-over-tor.md)) carries its media over the Moss
onion, meeting at rendezvous the way a Tor onion service does. Each side
registers a mailbox at a consenting relay it keeps a session with, under a fresh
id and onion key, and tells the other its address
(`<mailbox>.<relay>.<key>`) in the call's MLS-authenticated signalling, which
for such a contact already goes over Tor. Each side then builds a route through
its own relay to the other's relay, which hands the packet down the session the
mailbox was registered on; Moss never dials a mailbox and no address names a
node, so neither side learns where the other runs. The two sides never wait at
one relay, and the side with the greater address moves when they chose the
same one. Routes are two relays, or three of distinct self-declared operators in
the maximum mode. Every relay Mosh runs declares `mosh/<host>`, one operator
per hosting provider and site (MOSH-193, 2026-12-09): with no relays of other
operators on the network yet, a maximum route would otherwise never open. It
then crosses three servers, so seizing or tapping one of them does not expose
both ends; Warsaw and Frankfurt share a provider (OVH), and nothing protects
against Mosh itself. Revisit once others run relays. Spores switch from `mosh`
to these tags once a release that names them "Mosh" is out; until then `mosh`
still reads as Mosh. A relay that declares nothing is an operator of its own.
Tags are self-declared, like Tor's relay families: they keep honest operators
apart and prove nothing about a dishonest one, so one party running several
untagged relays still counts as several operators, and a relay may claim
`mosh` or `mosh/…` falsely, up to all three hops of a maximum route. The header
names each relay "Mosh" (tag `mosh` or `mosh/…`) or
"участник сети" by that tag and shows no other name. DTLS-SRTP stays end to end ([ADR 0051](0051-dtls-srtp-with-mls-authenticated-fingerprints.md)).

A call is anonymous when either side wants it, and then never goes direct by
itself: when the onion path cannot be built the user is asked to call directly,
which shows the other side the IP. Declining ends the call. A node that just
started or woke knows no relay until adverts reach it, so a leg Moss refuses
opens again every 5 s for as long as the call lasts; the path counts as failed,
and the user is asked, only once one leg has been refused for 90 s, and a leg
that opens later still carries the call (MOSH-192). A side tells its
node only once its own user agreed, the call goes direct only once both did,
and the node moves after such a call as it does when trust is taken back
([ADR 0059](0059-the-node-id-rotates-and-only-room-members-learn-it.md)).
"Always anonymous" never asks, and turned on mid-call it takes back the
agreement: that side tells the other, which stops telling its node, and both
go back to the onion (MOSH-185). A node that moves takes its rendezvous with
it, so its calls open them anew. The header names the path from what carried
the last packet. Every onion packet is a 2,114-byte Sphinx packet and each relay
carries both directions of a call within its owner's budget (256 KiB/s by
default), so onion calls pace by packet and hold video to a low rate. That
budget is a limit shared by everyone the relay carries: calls that meet at
one relay split its 256 KiB/s, and Mosh does not raise it. A side
that paid every relay of its route with Mosh+ tokens paces video as a direct
call does ([ADR 0047](0047-plus-production-periods-and-wallet-recovery.md)).

A relay can also take a route and then drop what crosses it, which Moss
never reports (MOSH-191). So each side watches what arrives from its peer,
and any call packet counts. With microphone and camera off, two native
engines measured over 90 s still sent ICE checks every 2.5 s from callee to
caller, the longest gap 2.52 s, and ICE checks with RTCP receiver reports
the other way, the longest gap 1.45 s. A path that brought the peer's
packets and then brings none for three such gaps, 7.56 s, is silent. So is
one whose first packet does not arrive within 40 s once this side's media
started, its rendezvous was renewed or its route turned to the peer's new
rendezvous: the peer opens its route within Moss's 15 s, or after a
refusal once more 5 s later, and 5 s more cover telling it over Tor.

Only the side that hears nothing acts, and only on what ends its inbound
path. It opens a new rendezvous away from the peer's relay and tells the
peer. Its own route stays as it is, so the peer still hears it, keeps its
own rendezvous and routes to the new one through fresh relays. The peer's
first packet can only arrive there, and then this side's route moves there
too: Moss signs a route's packets with the mailbox it was built from, and
the peer now takes only the new one's. The peer in turn hears nothing from
the moment its new route opens until this side's route moves, and waits
for that rather than renewing its own rendezvous. The new rendezvous waits
at the node's guard. That relay sees the node's address, and a contact that
stays silent on purpose must not walk the guard, call after call, onto a
relay it runs, so a renewal retires the guard with
`Moss_RetireOnionRendezvous`, which puts it last in the node's rendezvous
picks for 10 minutes, only when no call did so in the last 30 minutes. A
path renews once per silence. Still silent 40 s later, it counts as failed
for as long as it stays so, and the user is asked as above; packets that
come back keep the call, and a path that then carries it for 60 s without
a gap may renew again. The native call holds a path that brings nothing
from the peer, so the question comes within its 120 s hold, with time to
answer.

A renewal cannot mend a direction that dies at the peer's own rendezvous
relay, its guard, when that relay drops what the peer sends into it: the
peer still hears this side, so it keeps its guard and routes from it again,
and this side asks to go direct once the renewal brought nothing. Moss also
refuses a route whose two end relays share a subnet. Mosh treats that as
it treats both sides choosing one relay, and the side with the greater
address moves its rendezvous. Each node judges subnets by the relay
addresses it knows, so a clash that only one side sees is retried like any
refusal until the path counts as failed.

For [issue 46](https://github.com/redstone-md/mosh-flutter/issues/46), use one
established native engine for audio and video, with all network media carried
by Moss. The main process retains the media owner and its capture, codec,
encryption and playback lifetimes; the separate desktop window receives bounded
video frames for presentation and sends call-bound commands. This preserves the
working call when its presentation process fails and avoids separate audio/video
transport implementations.

Moss owns routing and transport capacity; Mosh owns call admission, device consent
and media processing. Extend Moss when required without introducing another
mandatory server. Relays have a bounded aggregate budget and agreed flow budgets,
with capacity preserved for messages/control and audio prioritized over video.
Increasing every node's default rate alone does not establish those guarantees.

Native ownership resolves the media placement proposed in
[ADR 0012](0012-port-strategy-what-goes-to-dart-vs-mosh-core.md) for this feature.
Moving the engine into the call window would simplify rendering but make media
depend on that process. Keeping a separate video engine beside the current voice
pipeline would duplicate timing, recovery and adaptation work. The chosen boundary
instead requires explicit frame IPC and reproducible native packaging.

The exact engine remains subject to the
[adoption gates](../Proposals/issue-46-video-calls.plan.md#preferred-feasibility-candidate).
Prove native builds, directed Moss media and desktop frame delivery before replacing
the working voice implementation. Existing call-client protocol compatibility is
not required; all participants upgrade together.

Hardware encoding is preferred when the chosen engine and device support it,
but is not a first-release requirement. A software path must pass sustained
720p/30 quality, latency, UI responsiveness and thermal checks. Missing camera
or microphone permission must preserve the remaining receive/send capabilities
instead of making capture a prerequisite for receiving media.

A video start opens local preview; outgoing media waits for confirmed answer
and device selection. The receiving camera stays off until its user enables it.
Turning a camera off stops capture and releases the device. Minimize preserves
capture choices; device loss preserves other capabilities, and reconnect must
not override a user's disabled camera or microphone. Call-window selectors reuse
initial audio settings. The native owner enforces these rules independently of
renderer lifetime and animation.

Three departures from the MOSH-179 wording are accepted. A call goes direct
only once both users agreed, where the spec asked for one side's consent,
since a direct call shows each side the other's IP. With "always anonymous"
the question is never asked, so such a call never goes direct. After a
consented direct call the node moves, so the IP the other side saw no longer
leads to it.
