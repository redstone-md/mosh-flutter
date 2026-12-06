# ADR 0059: the node id is new with every node, and only those it talks to learn it

Date: 2026-12-04
Status: Accepted (MOSH-178, spec MOSH-173). Completes
[ADR 0057](0057-account-id-is-not-the-node-id.md); builds on
[ADR 0058](0058-anonymous-dms-over-tor.md).

## Context

ADR 0057 split the account id from the node id in name only: the account key
was still the Moss node key, so anyone holding an account id could ask the
Moss overlay for that node and learn its IP. ADR 0058 hides an untrusted
contact's traffic behind Tor, but the account id it knows still pointed at the
node.

## Decision

**Account key.** Every installation holds an Ed25519 account key of its own
(`mosh-core/src/account_key.rs`). It signs invitations, KeyPackages, org and
signed envelopes, channel and group proofs, and the account id is its public
key. It lives in the encrypted store where Moss's identity used to (the table
keeps its name `moss_identity`) and never reaches Moss. Signing needs no
running node: an untrusted contact's invitation opens no room on Moss
(ADR 0058), so while no node runs the DM transport signs with the key read
from the store, the same key the next node loads.

**Node id.** Moss gets no keystore, so every node it births has a fresh
network key. The node id changes on every launch, after a suspend, when a
contact the node was announced to loses trust, and when "always anonymous"
is turned on (`MossNode::rotate_network_id`: stop and re-init under the
exclusive lease, every registration restored). The node id never appears
beside the account id in anything public.

**Address book.** One process-wide book (`node_addresses.rs`) maps an account
to the latest node it announced, by the announcer's clock. Everything that
dials by account (DM rooms and packets, calls, device-link streams, history
recovery, diagnostics) asks it; an account it does not know is not dialled.

**Who learns the node.**
- A trusted DM contact: each trusted session sends an MLS `NodeAddress`
  control frame to its group (the contact's devices and our own) with the
  account and the node, again after a move and with each new Hello, like ICE
  candidates over a call's signalling channel. The receiver takes it only for
  the account the MLS sender speaks for. Untrusted sessions and "always
  anonymous" send nothing.
- Members of a group, org, own-devices or trusted DM room: while a node lives,
  it signs its address with the account key and publishes it on the
  `mosh-node-address` channel of each such room, at once after joining or
  moving, when a member moved or appeared, and every 20 seconds; a room
  nobody hears yet is retried with a doubling pause. Moss names the
  publishing node of each room frame, so a claim counts only from the node it
  names. A DM room is on Moss only while its route is direct, that is while
  its contact is trusted and "always anonymous" is off. Linked devices that
  joined the chat later, or restarted, learn nodes there before any MLS frame
  reaches them. Each device tells every sibling the contacts its own chats
  hold back (some chat names them and does not trust them, whether it is
  live, pending, waiting on an admission or kept only as a record), at once
  and again whenever that changes, until the sibling says it took them
  (`devices/sibling_holds.rs`). Each set carries a counter its sender
  raises with every change, and a device keeps only the highest, so a set
  that arrives late never replaces a newer one. A device trusts no contact a sibling holds
  back, so a chat a sibling has not handed it yet never lets it meet that
  contact on Moss. A newly linked device trusts no contact, so every chat
  goes through Tor, until each device listed before it in the roster has
  told it. What it was told is stored for the roster entry that linked it,
  so a restart keeps it, and a device revoked and linked again asks anew;
  a sibling that left the roster stops counting. A sibling that is offline,
  or runs a build that never answers, keeps a new device on Tor: that costs
  latency, never a chat. A sibling that holds a contact back and then goes
  offline keeps that contact on Tor on its siblings until it is heard
  again. Taking trust back always moves the node, and before it moves
  every DM room follows its route, so a room that lost the direct path is
  left before the new node could be announced in it.
- Own devices: a pairing room named after the QR secret during linking, then
  an own-devices room named after a secret the approval hands to the joining
  device (`device_link/rooms.rs`). Both names are hashes.

**Groups follow the DM rule.** A group's room goes through the same
`RoutedDmTransport` as chats, so one policy judges both
(`routed/members.rs`). The room is on Moss only while "always anonymous" is
off and every other member is known and trusted: some trusted chat names its
account and no chat with it is untrusted. Anyone else, including a member
whose account is not known yet, keeps it off Moss. Then the room is never
joined there, so it is neither announced in nor seen, and each frame goes to
every member's onion on its own Tor stream. A group on Moss still hands a
frame over Tor to a member the direct path cannot reach.

**A group's Moss room is known only to admitted members.** The creator mints
a room secret (`private_group_runtime/room_secret.rs`) and the room on Moss
is named after its hash, never after the invitation. The admin seals the
secret into each Welcome under the joiner's MLS exporter key, and only for a
joiner the group stays on Moss with; a member who holds no secret keeps the
group off Moss. Members also hand the secret on with their route claims,
sealed for the current epoch, while the group is on Moss for them, so a
member admitted while the group was off Moss learns it once the group comes
back. When a leaf leaves the group, the secret it knew is stale: its holder
keeps the group off Moss and, as soon as the group is on Moss for it again,
draws a new secret, which it hands to each member one by one, sealed for an
epoch the leaver is not in. The secret goes stale at the very commit that
takes a leaf out, own or received, rejoins that replace a leaf included, and
the stale mark is stored in the same write as that commit, not at the
member's next look at the members: so an admin never seals it into a Welcome
it builds in the same turn, a joiner that applies a removal along with its
Welcome drops it, a member that was away while someone joined and left
again still notices, and a crash cannot bring the secret back. A Welcome
replayed to a joiner that lost it carries the secret only while it is still
the admin's current one, and one saved before the admin noted which secret
it carried goes without it. Of two secrets the one drawn in the later epoch
stands, so members that draw at once agree; a member refuses one handed on
as drawn after the epoch it was sealed for, which would outrank every later
secret and outlive the removals in between. A frame for one member, such as
a KeyPackage or a Welcome, goes to that member's node where the route is
direct and the node is known, and to its onion otherwise; it is never
published in a room.

A plain group's MLS leaves carry display names, so members prove who they
are with claims. A claim is signed with both the account key and the MLS
leaf key and says that this account, at this leaf, answers at this onion
(`private_group_runtime/routes.rs`). The joiner's claim rides in its
KeyPackage. The admin hands every claim it holds to the joiner in the
Welcome. Each member repeats the claims it holds in a `MemberRoutes` control
frame once per epoch, every minute, and whenever its own route changes. A
claim also says whether the group is off Moss for its member, and when that
was said; the newest claim per member stands. Trust is each member's own, so
one member may keep the group on Moss while two others who hide from each
other keep it off: a sender on Moss publishes in the room and also hands the
frame over Tor to every member whose claim says it is off Moss. A group invite names its inviter's
account and onion, signed with that account's key for this group. The
signature vouches for the inviter alone, so until the Welcome and the
members' claims show who else is in the group, the joiner keeps the group
off Moss; it knows no room name anyway. Its KeyPackage goes to the
inviter's node only when the invite's signature verifies and the inviter is
a trusted contact, and to the inviter's onion otherwise, so a forged invite
cannot borrow a trusted contact's name. An acting admin keeps Tor running,
so a joiner who hides from it still reaches it. When a group has to leave
Moss, the node moves, as for a DM, and the group's wakes go through Tor.
Directed history replies in a group off Moss go to the recipient's onion on
`group-history/<group>`. Tor names no sending node, so such a frame is bound
by its signed sender and recipient keys alone; Moss never files a frame on
that channel, since over Moss a history frame must come from its signer's
node.

**Orgs follow the group rule** (`org_runtime/routes.rs`). An org's room goes
through the same route policy: it is on Moss only while every other roster
member is known by an onion and trusted, and "always anonymous" is off.
Members claim their onion, whether the org is off Moss for them, and when
that was said in their Hellos, which the org key's roster gates and the
account key signs. Each member in the roster repeats the Hellos it holds to
every member every minute, so all learn each other's onions. A joiner knows
no member yet, so the bundle names a door: a member's account and onion,
signed with the org key for this mesh (`org_runtime/bundle.rs`). The joiner
sends its Hello there over Tor and the door answers with the roster; a door
the org key did not sign is ignored. The member at the door keeps Tor
running. The org's room on Moss is named after a secret only roster
members hold (`org_runtime/room.rs`), never after the bundle's mesh id. An
admin draws it, or any member that waited a minute in the roster without
hearing one, and each member hands it to every other roster member, sealed
to that member's account key, while the org is on Moss for it. A member
taken off the roster keeps the secret, so those who stay draw a new one
under the new roster version; the one drawn under the later version stands.
A member never takes a secret drawn before a removal it may not have seen
from a sender whose roster is older than that removal, so one that still
waits for its first secret cannot be handed the old one by a member that
has not seen the removal yet. A removal it may not have seen is one it saw
in a roster diff, a version it skipped, or anything before the first roster
it saw, which covers a joiner whose first roster already lacks the removed
account. Any of these also makes a secret it holds from before stale, so it
never hands one on that a removed member may know. Nor does it take a
secret drawn or sent under a roster newer than its own, since it would hand
it on to its own roster, which may still list the account the secret was
drawn to shut out; the sender hands it on again later. Whatever it holds, a
member seals a secret only to a roster at least as new as the one it was
drawn under, since the removed member's own build is no guard. The sender
names its roster version beside the sealed secret. The removal version is
stored with the room secret, and written before the roster that shows it,
so a restart keeps it; a roster whose removal the store refused is not
taken. A record from a build that kept no removal version counts one at
the roster it holds, so the org draws a new room.

**A channel never names the account** (`channel_runtime/pseudonym.rs`).
Anyone may join a public channel, and Moss names the node beside every
frame published there, so a member who holds a user's account id would map
it to the node if any frame named it. Each installation therefore speaks in
a channel under a key derived from its account key and the channel's name:
it signs texts, files, deletions and history, and it is the member's id
there. Nothing else does: a channel publishes no node address (Moss names
the node anyway, and nothing in a channel dials one) and no Mosh+ badge,
and its deletions carry a proof the channel key makes for itself instead of
the account certificate, which would name the account. Own devices are strangers to
each other in a channel, so one device cannot delete another's channel
message. A DM offer has to name the offerer's account, so it is
sealed (HPKE) to the target's channel key, and an invitation aimed at a
channel key counts as aimed at this installation. The member who takes the
offer learns which account spoke under that key, and so where its node
runs while it stays in the channel; the offerer learns the same of the
member once the DM starts. That is the price of starting a DM from a
public channel.

**Channels** have no Tor carrier: a public channel has no roster. With
"always anonymous" on, their rooms leave Moss before the node moves, and they
come back when the setting goes off. While a channel is off Moss, it is
silent. While a channel is on Moss, its header says that its members see the
user's IP.

## Consequences

- An account id alone leads nowhere: Moss knows no node under it, and an
  untrusted contact or a stranger is never told the node.
- A group with someone the user does not trust never shows that person the
  node, and an invitation alone finds no member on Moss: the room's name is
  unknown to its holder, who reaches the admin over Tor.
- A removed member keeps the old room secret, but the room moves away from
  it once a remaining member for whom the group is on Moss draws a new one
  (MOSH-178). Until then the members that noticed the removal keep the group
  off Moss. A member admitted while the group was off Moss gets the secret
  from the first member it is on Moss with.
- A joiner the admin trusts but another member does not may see that
  member's node if the member rejoins the room before it processes the Add.
- Admission needs the inviter: the KeyPackage goes to the inviter alone. A
  plain group's Welcome has to come from the inviter anyway, but in an
  org-bound group another roster admin no longer hears it.
- A member that trusts everyone puts the group on Moss even when the others
  hide from each other; its frames reach the others over Tor, since each
  member says which way it takes (MOSH-178). A joiner says so only once it
  holds the Welcome, so its first epoch on Moss may be heard late.
- When "always anonymous" is off, a public channel still shows our node to
  its other members while we are in it. Carrying it over Tor needs a carrier
  with a roster of onions, which it does not have.
- An org with a stranger in it is reachable only through a door: a bundle
  without one, which every bundle issued before MOSH-178 is, gives a joiner
  no way in while the org is off Moss for it. The org's admin tool has to
  sign the door (`org_runtime::with_door`).
- Our own linked devices count as trusted members of every room (MOSH-178):
  a group of trusted contacts and our devices stays on Moss. When a device
  leaves the roster, every room is judged again and the node moves.
- Moss keeps retrying connect targets the node registered, including node
  ids of accounts that moved; there is no export to drop one.
- Revoking a device rotates the own-devices room (MOSH-178): the revoker
  draws a new room secret and sends it, inside the signed roster notice, only
  to the devices that remain. It keeps the old room until each of them
  acknowledged the notice, so none is cut off. Until then the revoked device
  can still read the old room. Two devices revoking at the same time may end
  on different secrets; that case is not reconciled yet.
- A call to an untrusted contact meets at Moss onion rendezvous and needs no
  node id (MOSH-179); one that goes direct with both users' consent tells the
  node and moves it afterwards.

## Further Notes

- An anonymous public channel needs a design of its own, for example
  posting through onion relays, since a channel has no roster to carry it
  over Tor member by member. Until then "always anonymous" keeps channels
  silent.
