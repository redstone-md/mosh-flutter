// Certificates for operator-run fast relays (MOSH-180). Moss clients treat a
// relay as fast only with a certificate from the authority key they pin, so
// a relay cannot name itself one. The certificate is
//
//   expires (Unix seconds, 8 bytes big endian) || Ed25519 signature over
//   "moss-fast-relay-cert/v1\0" || relay node id (32) || token key id (32) || expires
//
// The authority is an Ed25519 key of its own, not the token key: that one
// signs any blinded message a Mosh+ device sends, so it would sign a
// certificate for anyone's relay.
//
// Run on the issuer's host for each relay, which puts the answer in its Moss
// config (onion_relay.fast.certificate):
//
//   FAST_RELAY_AUTHORITY_KEY_FILE=authority.pem FAST_TOKEN_KEY_FILE=tokens.pem \
//     node src/fast-relay-cert.ts <relay node id, hex> [days, default 90]
//
// It prints {certificate, authority, expires}; builds pin `authority`.
import { createPrivateKey, createPublicKey, sign, type KeyObject } from "node:crypto";
import { readFileSync } from "node:fs";
import { TokenIssuer } from "./tokens.ts";

const LABEL = new TextEncoder().encode("moss-fast-relay-cert/v1\0");
const ID_BYTES = 32;

/** The certificate that relay `relayId` redeems tokens of `tokenKeyId` until `expires`, base64. */
export function certifyFastRelay(authority: KeyObject, relayId: string, tokenKeyId: Uint8Array, expires: Date): string {
  const relay = Buffer.from(relayId, "hex");
  if (relay.length !== ID_BYTES || relay.toString("hex") !== relayId.toLowerCase()) {
    throw new Error("the relay node id must be 32 bytes of hex");
  }
  if (tokenKeyId.length !== ID_BYTES) throw new Error("the token key id must be 32 bytes");
  const until = Buffer.alloc(8);
  until.writeBigUInt64BE(BigInt(Math.floor(expires.getTime() / 1000)));
  const signature = sign(null, Buffer.concat([LABEL, relay, tokenKeyId, until]), authority);
  return Buffer.concat([until, signature]).toString("base64");
}

/** The authority's public key as clients pin it: base64 of the raw 32 bytes. */
export function authorityKey(authority: KeyObject): string {
  const spki = createPublicKey(authority).export({ type: "spki", format: "der" });
  return spki.subarray(spki.length - ID_BYTES).toString("base64");
}

async function main(args: string[]): Promise<void> {
  const [relay, days = "90"] = args;
  const authorityFile = process.env.FAST_RELAY_AUTHORITY_KEY_FILE;
  const tokenFile = process.env.FAST_TOKEN_KEY_FILE;
  if (!relay || !authorityFile || !tokenFile) {
    throw new Error("usage: FAST_RELAY_AUTHORITY_KEY_FILE=… FAST_TOKEN_KEY_FILE=… node src/fast-relay-cert.ts <relay id> [days]");
  }
  const authority = createPrivateKey(readFileSync(authorityFile, "utf8"));
  if (authority.asymmetricKeyType !== "ed25519") throw new Error("the authority key must be Ed25519");
  const pem = readFileSync(tokenFile, "utf8");
  const tokens = await TokenIssuer.fromPkcs8(Buffer.from(pem.replace(/-----[^-]+-----|\s/g, ""), "base64"));
  const expires = new Date(Date.now() + Number(days) * 86_400_000);
  const certificate = certifyFastRelay(authority, relay, tokens.keyId, expires);
  console.log(JSON.stringify({ certificate, authority: authorityKey(authority), expires: expires.toISOString() }));
}

if (import.meta.main) await main(process.argv.slice(2));
