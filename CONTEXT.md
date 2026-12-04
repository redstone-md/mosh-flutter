# Ubiquitous Language

Glossary of domain terms. Definitions only — no implementation details.

## First-run setup

The initial Mosh setup presented once on a new installation before entering
conversations. It covers the user's name, device linking and network preferences.
_Avoid_: onboarding menu, conversation launcher.

## Mosh display name

A user-chosen name shown to conversation participants. It is a label, distinct
from the stable Mosh user id and device identity.
_Avoid_: username, account id.

## Organization (org)

A signed membership document (roster), not a server or infrastructure. An
org's identity **is** its root public key.

## Org root key

Ed25519 keypair held exclusively by the org admin's tooling. Signs rosters.
Its public half is the org's identity and trust anchor.

## Roster

The canonical, versioned, org-root-signed document listing current members.
Membership in the org is defined as presence in the latest verified roster —
nothing else grants or preserves membership.

## Member

A person in an org, identified by their [[account id]]. In any org context
the account id is the sole durable identity anchor, at every layer including
the crypto layer (ADR 0057).

## Account id

The durable public name of one installation: the hex public key of its
identity signing key. Who sent a frame, who is in a roster or a DM, who a
call rings, is always an account id. Sender authenticity against it is
proven by the org signed envelope; the gossip transport itself does not
authenticate senders. See ADR 0057.

## Moss peer-id

The network address of an installation's Moss node. Only the transport
resolves an [[account id]] to it, and it may change (MOSH-178). Today it is
the same key as the account id.

## Mosh user

A person represented by one stable user id across linked installations.
The first device's public signing key anchors that id. It differs from a
device id, an [[account id]] and a conversation's MLS fingerprint.

## Device

One installation with its own signing key, account id, MLS clients and
connections. Its device id identifies its signing public key. Linking
authorizes a device without copying another installation's private keys.

## Device roster

The private, signed list of devices authorized to act as one Mosh user.
The first device signs genesis. Each addition extends that verified list
and carries a signature from an existing device. Distinct from an org roster.

## Device link

A one-time QR exchange that adds an independent installation to a Mosh user's
device roster after approval on a trusted device. Possession of the QR starts
the exchange; entering the new device's code authorizes that exact device.

## DM MLS client

One device's independently keyed membership in a private DM. Linked devices
are separate clients of the same Mosh user in one conversation. They share
the conversation's contact and message ids, not private keys or MLS state.

## MLS fingerprint

Derived from a per-conversation MLS signature key. Ephemeral relative to a
person: differs per conversation, not usable as a durable member identifier.
Contrast: [[account id]].

## Org admin

A member whose roster entry carries `role: admin`. In org groups, authority
to change group membership derives from this roster role. Distinct concept
from [[Group admin]].

## Confirmation code

The first 12 hex characters of a joining member's [[account id]], shown to
them at join time and relayed to the org admin out-of-band. Proof that a
pending join request belongs to a known person. Approval is impossible
without it. (Not a "short hash for disambiguation" — that meaning is dead.)

## Conversation

A place where people exchange messages: a message list, a composer,
attachments, delivery status, and a way to leave. Mosh has three kinds — a
DM between two people, a channel, and an [[Org group]] — and each one is the
same conversation with its own membership and authority rules on top.

## Org group

A [[Conversation]] bound to an [[organization]] at creation (the binding is
the org's identity). The binding — not membership overlap — is what makes a
group "organizational": it activates roster-derived authority and
revocation enforcement. A group without a binding is a plain private group;
no org ever touches it. Org groups are created deliberately by members
(ad-hoc); the org does not auto-create or auto-populate groups.

## Group admin

The single per-group authority in **non-org** private groups (a
[[Conversation]] with no org binding), tracked by MLS fingerprint and
transferred by handoff. Does not exist in org groups — org groups derive
authority from the roster instead.

## Read receipt

A counterpart's MLS-authenticated notice that the user opened the
conversation — rendered as the existing delivery ticks changing color,
never as a third tick. Off by default and symmetric: a user who does not
send receipts does not see others'. DM only; channels never carry it.
_Avoid_: read tick, "delivered" (that term is taken by [[Delivery]])

## Delivery

The runtime-level fact that a message's frame reached the counterpart's
runtime (MLS-encrypted ack, two ticks). Says nothing about the user having
seen anything. Distinct from [[Read receipt]].

## Typing indicator

A live "the counterpart is typing" signal (emit-on-input, ~3s refresh, 5s
expiry), MLS-encrypted so a mesh bystander cannot forge it. DM and groups;
channels never carry it.
_Avoid_: typing status, composing
