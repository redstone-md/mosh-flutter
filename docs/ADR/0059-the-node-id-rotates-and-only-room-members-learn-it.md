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
- Members of a channel, group, org, own-devices or trusted DM room: while a node lives,
  it signs its address with the account key and publishes it on the
  `mosh-node-address` channel of each such room, at once after joining or
  moving, when a member moved or appeared, and every 20 seconds; a room
  nobody hears yet is retried with a doubling pause. Moss names the
  publishing node of each room frame, so a claim counts only from the node it
  names. A DM room is on Moss only while its route is direct, that is while
  its contact is trusted and "always anonymous" is off. Linked devices that
  joined the chat later, or restarted, learn nodes there before any MLS frame
  reaches them. Taking trust back always moves the node, and before it moves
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

A plain group's MLS leaves carry display names, so members prove who they
are with claims. A claim is signed with both the account key and the MLS
leaf key and says that this account, at this leaf, answers at this onion
(`private_group_runtime/routes.rs`). The joiner's claim rides in its
KeyPackage. The admin hands every claim it holds to the joiner in the
Welcome. Each member repeats the claims it holds in a `MemberRoutes` control
frame once per epoch and every minute. A group invite names its inviter's
account and onion, signed with that account's key for this group. Until the
Welcome, the joiner judges the group by the inviter. An invite whose
signature does not verify keeps the joiner on Tor, so a forged invite cannot
borrow a trusted contact's name. When a group has to leave Moss, the node moves, as for a DM, and
the group's wakes go through Tor. Directed history replies travel node to
node, so an anonymous group sends none.

**Channels and orgs** have no Tor carrier: a public channel has no roster,
and an org's roster names no onions. With "always anonymous" on, their rooms
leave Moss before the node moves, and they come back when the setting goes
off. While a channel or org is off Moss, it is silent.

## Consequences

- An account id alone leads nowhere: Moss knows no node under it, and an
  untrusted contact or a stranger is never told the node.
- A group with someone the user does not trust never shows that person the
  node. A trusted-only group still shows the node to anyone holding its
  invitation, because the invitation opens the Moss room before the admin
  admits the joiner. Once the joiner is admitted and judged, the room leaves
  Moss and the node moves, but the IP was already seen. A new member who
  trusts the inviter is in the same position the other way round.
- When "always anonymous" is off, a public channel or an org still shows our
  node to its other members while we are in it. Carrying them over Tor needs
  a carrier with a roster of onions, which they do not have. This is an open
  question for MOSH-173.
- Our own linked devices count as trusted members of every room (MOSH-178):
  a group of trusted contacts and our devices stays on Moss. When a device
  leaves the roster, every room is judged again and the node moves.
- Groups that are off Moss do not recover history from other members.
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
