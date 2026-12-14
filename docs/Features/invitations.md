# Invitations

Creating a personal-chat invitation saves it in the encrypted native store.
Generating, copying or replacing a link does not add a chat to the recent list.
Each new invitation is independent. Leaving the creation screen or restarting
the application keeps saved invitations usable and available on that screen.

The chat becomes visible after either Open chat or the first counterpart's
validated MLS admission. That decision persists. Going offline or restarting
does not hide the chat or make its invitation available again. Repeated Open
chat actions return the same conversation.

Saved invitations are listed newest first. Each records when it was created,
strictly later than any saved one; records from before that read as oldest.
Replacing a link keeps its place.

Saved unopened invitations have Copy, Open chat, Replace link and Delete
actions. Delete asks for confirmation, then removes the invitation from memory
and the native store and closes its room, so its link admits no one and it does
not return after restart. If the counterpart was admitted meanwhile, nothing is
deleted: the chat stays and the screen says so. An
opened chat awaiting its counterpart also offers Copy and Replace in its header
menu. The native `invite_available` field controls these actions. Connection
status and display names cannot determine whether an invitation is consumed.

Invitation cards emphasize Open chat with the filled primary button. Copy and
Replace link share neutral outlined styling. All actions share typography,
padding, height and corner geometry; setup retains its larger themed text.
Copy feedback changes only the label and icon, preserving secondary emphasis.

Replace link preserves the session, mesh, MLS keys and existing chat-list entry.
It saves a new signed admission token before returning the new URI. A refused
save preserves the earlier URI. Both raw and authenticated KeyPackages must
carry the current token; removing the token cannot bypass replacement. Admission
already received by the creator wins a replacement race. After admission,
replacement is refused and the admitted conversation continues.

Invitations have no application expiry. The first independent counterpart
consumes one permanently. The native store saves that fact, its MLS signer and
the corresponding Welcome together before publishing Welcome. Repeated packages
from the admitted signer receive the cached Welcome after restart. A different
signer cannot obtain it. Authorized linked-device admission keeps its existing
separate protocol.

## Link format

New signed personal-chat links use `mosh://invite/<base64url>` and contain all
verification data. No lookup server or extra network request is needed. A
normal signed link is 294 characters; saved invitations with a replacement
token are 305 characters. Targeting a particular installation adds 43 characters.
The target, route, token and full MLS signing key are covered by both the Moss
identity and MLS signatures.

Legacy query-string links and stored records remain readable. Legacy records
remain visible. Restoring their actual MLS membership prevents an already
admitted counterpart from being mistaken for an unused invitation when no
message history exists. Linked clients belonging to the local user do not count
as a counterpart.

Older versions did not persist Welcome. A restored, already connected legacy
counterpart reconnects through authenticated Hello without that cache. If its
initial Welcome was lost before the creator restarted an older version, the
legacy record cannot recover it; create a new invitation. Returning an error
locally or adding the same MLS member again cannot repair that missing Welcome.
New admissions persist Welcome before publication and can resend it after
restart.

Personal-chat and group invitation cards show the complete link, wrapped, so
its `mosh://invite/` start stays visible. Copy uses the same URI. Group and device-link protocols retain their existing
formats; only the shared group-card presentation changes.

See [ADR 0042](../ADR/0042-durable-compact-dm-invitations.md) for wire and storage
details. Focused native tests cover hidden creation, durable opening, independent
invitations, newest-first order, deletion and its refusal after admission,
replacement refusal, old/tokenless admission rejection, admission
races, Welcome retry and consumption after restart. Codec tests cover every
signed byte, malformed encodings and extended legacy transcripts. Flutter
recognises a compact link by its prefix and canonical Base64URL only, and its
tests cover every flag combination, broken encodings and appended fields; Rust
owns the byte layout and signature verification.
