# mosh-wake

iOS gives a closed app no process to listen on Moss with, so a call or a
message to an iPhone could only arrive while Mosh is open. Android has
background waiting, but the user, battery savers and vendor firmware stop
it. This service wakes the phone: a contact's Mosh asks it for a push, and
it sends Apple, or Firebase Cloud Messaging for an Android phone, a push
that names nobody. A message push may carry the new texts sealed for the
phone, which only the phone opens; the message itself arrives over Moss
when Mosh connects. The plan and its trade-offs are in
[docs/Proposals/ios-background-delivery.plan.md](../docs/Proposals/ios-background-delivery.plan.md)
and, for Android, [ADR 0055](../docs/ADR/0055-android-wakes-through-fcm.md).

The service keeps a random wake handle and the phone's push tokens, the
request handle each phone joined, and the request handles a reset
retired, each with the handle it was rotated into. It does not see who asks for a wake or what the wake is for beyond
"message", "call" or "request". Request limits and the fast-token
quota live in memory and nothing about callers is written down.

## API

| Request | Body | Answer |
| --- | --- | --- |
| `POST /v1/devices` | `{apns?, voip?, environment}` or `{fcm}` | `201 {handle, secret}` |
| `PUT /v1/devices/:handle` | same, with `Authorization: Bearer <secret>` | `204` |
| `DELETE /v1/devices/:handle` | `Authorization: Bearer <secret>` | `204` |
| `POST /v1/wake` | `{handle, kind: "message", preview?}`, `{handle, kind: "call", call}` or `{handle, kind: "request"}` | `202`, `404`, `429`, `502` |
| `PUT /v1/devices/:handle/request` | `{secret}`, with `Authorization: Bearer <secret>` | `204`, `410` |
| `POST /v1/requests/rotate` | `{from, to}` | `204`, `410` |
| `POST /v1/fast-tokens` | `{certificate, delegation, signature, requests}` | `200 {responses}`, `400`, `403`, `413`, `429` |

An iPhone registers its APNs tokens in hex, with `environment` `sandbox`
(Xcode builds) or `production` (TestFlight and the App Store). An Android
phone registers `fcm`, its Firebase installation id, used for both kinds; a host without a
Firebase key refuses it. Either may move to the other under the same
handle. The phone keeps the secret and shares the
handle with its contacts inside the encrypted chats. A wake answers `404`
when the handle is unknown or has no token for that kind, so the sender can
stop using it, and `429` when the phone took 30 message wakes in the current
minute window, or a call wake in the current 10-second one. The windows are
fixed, so a burst across two of them can reach twice the limit; the limits
stop floods, they do not pace. `preview` is base64url
of at most 3800 characters, so the push stays within the 4 KB Apple and
FCM take.

### Request wakes

A message request to a contact address
([ADR 0056](../docs/ADR/0056-contact-address-and-message-requests.md))
has no chat to carry a wake handle, so the address's link carries a
request handle instead. Every device of the account derives the same
request secret from the address, and the handle is
`base64url(SHA-256("mosh-wake-request-v1" || secret))`, both 43
characters. A phone joins the handle by sending the secret along with its
own device secret, so only the account's devices can join and the link
alone joins nothing; a phone is under one request handle at a time. A
request wake fans out to every phone under the handle: an Android phone
gets `{kind: "request"}` and nothing else, an iPhone only the alert "New
message request", as iOS gives a closed app no process to take the request
with, so the owner opens Mosh to receive it. It answers `404`
when no phone can be woken, and `429` when the handle was woken in the
last 2 minutes or 10 times in the current hour, so a public link cannot
drain a battery, or when the same caller address woke it three times in
the current hour, so one link holder cannot spend the wakes real openers
need. An opener's first three wakes fit that share; its later ones in the
first hour may not. A reset sends the old secret as `from` and the new one as `to` to
`/v1/requests/rotate`:
the old handle's phones move to the new one, closed phones included, and
joining the old handle again answers `410`. Only a device holding both
secrets can name both handles. The service remembers which handle each
retired one was rotated into, and only that handle may rotate it back: the
rotation revives it and moves the phones back, as when a merge restores a
replaced address. A rotation onto a retired handle from any other handle
answers `410` and moves no phone. A rotation from a retired handle is a
repeat and changes nothing, so a device that missed a later reset cannot
reopen what it retired.

Apple gets an alert, or a VoIP push for a call. A request's alert
collapses, so the address's wakes stay one notification. Firebase gets a
high-priority data message to the installation id (`message.fid`) with no `notification`: `{kind: "call", call}`
that expires at once, `{kind: "message", preview?}`, or `{kind: "request"}`
that collapses and lives 5 minutes. Mosh's own
messaging service shows it, as FCM expects every high-priority message to
end in a notification.

### Fast-relay tokens

A Mosh+ device fetches tokens ahead of a call, and a fast Moss relay takes
one per route in exchange for the full video budget
([ADR 0047](../docs/ADR/0047-plus-production-periods-and-wallet-recovery.md)). The
tokens are Privacy Pass, publicly verifiable token type 2 of RFC 9578:
`requests` are up to 32 base64 TokenRequests, and the answer holds one
blind signature per request, in order. The service signs blinded messages,
so the token a relay later redeems is one it has never seen and cannot
tie to the account that asked.

Before signing it checks that `certificate` is a Mosh+ certificate of the
pinned issuer whose paid period covers now, and that the device asking
belongs to its account: `delegation` is the device's chain from the
account key, and `signature` is the device's Ed25519 signature over
`"mosh-fast-tokens-v1\0" || SHA-256(requests in order)`. The certificate
alone proves nothing, as peers receive it with every badge. An account
takes at most `FAST_TOKENS_PER_DAY` tokens per UTC day, counted in memory
and forgotten when the day turns; `429` past that. Devices ask through
Tor, so the service does not see their addresses either.

The route is on only when `FAST_TOKEN_KEY_FILE` and `PLUS_ISSUER_KEY` are
set. Clients and fast relays pin the token key's RFC 9578 Issuer Public
Key, not the PKCS #8 file.

### Fast relay certificates

Moss counts a relay as fast only with a certificate from the fast relay
authority that builds pin, so a relay cannot name itself one. The authority
is an Ed25519 key of its own: the token key signs any blinded message a
Mosh+ device sends, so it would sign a certificate for anyone. There is no
endpoint; the operator runs, on the issuer's host, for each relay Mosh runs

```sh
FAST_RELAY_AUTHORITY_KEY_FILE=/path/authority.pem FAST_TOKEN_KEY_FILE=/path/tokens.pem \
  node src/fast-relay-cert.ts <relay node id, hex> [days, default 90]
```

and puts the printed `certificate` into that relay's Moss config
(`onion_relay.fast.certificate`). Every relay Mosh runs, fast or not, also
sets `onion_relay.operator` to `mosh/<host>`, one name per hosting provider
and site (`mosh/dedi`, `mosh/ovh-waw`, `mosh/ovh-fra`), so a maximum-anonymity
route takes relays on three different hosts; the app shows each as Mosh
(MOSH-193). Relays configured before the release that knows these tags
declare plain `mosh` and switch once it ships. The printed `authority` is what builds
pin as `MOSH_FAST_RELAY_AUTHORITY`. A certificate covers the relay's node
id, the token key id and its expiry, and is revoked only by expiring.

## Running

```sh
npm ci
APNS_KEY_FILE=/path/AuthKey_XXXX.p8 APNS_KEY_ID=XXXX APNS_TEAM_ID=YYYY \
FCM_KEY_FILE=/path/firebase-service-account.json npm start
```

A host needs the Apple key, the Firebase key or both, and refuses
registrations for a push service it has no key for.

The other settings are listed at the top of [src/main.ts](src/main.ts). The
key comes from developer.apple.com: Certificates, Identifiers & Profiles,
Keys, then a key with Apple Push Notifications service. The Firebase key
comes from the Firebase console: Project settings, Service accounts,
Generate new private key; the account needs permission to send FCM
messages. All of them stay on the host. The service listens on 127.0.0.1:8790; put HTTPS in front
of it and set `WAKE_TRUST_PROXY=1` so the limits see callers' addresses.

`src/app.ts`, `src/requests.ts`, `src/http.ts`, `src/push.ts`,
`src/apns.ts`, `src/fcm.ts`, `src/jwt.ts`, `src/store.ts`,
`src/fast-tokens.ts`, `src/plus-proof.ts` and `src/tokens.ts` use only
web-standard APIs, so they move to a worker as they are;
`src/apns-http2.ts` and `src/sqlite-store.ts` are the Node side. A file
from before FCM is rebuilt once at start, keeping its devices, and one
from before request wakes gains their column and table.

## Checks

`npm run check` type-checks, `npm test` runs the API against stand-in push
services, the APNs sender against a local HTTP/2 server and the FCM sender
against a stand-in Google. The token issuer is checked against the RFC 9578
vector and against certificates and a refill request mosh-core built.
