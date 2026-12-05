// Fast relay certificates against the bytes Moss verifies: the fixture
// (test/fixtures/fast-relay-cert.json) is also checked by Moss's own test,
// internal/mesh/testdata/mosh-wake-fast-cert.json there.
import assert from "node:assert/strict";
import { createPrivateKey, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { authorityKey, certifyFastRelay } from "../src/fast-relay-cert.ts";
import { fromHex } from "../src/tokens.ts";

const fixture = JSON.parse(readFileSync(new URL("fixtures/fast-relay-cert.json", import.meta.url), "utf8"));
const authority = createPrivateKey(fixture.authority_pkcs8_pem);
const expires = new Date(fixture.expires_unix * 1000);

test("a relay's certificate is the authority's signature over relay, token key and expiry", () => {
  const certificate = certifyFastRelay(authority, fixture.relay, fromHex(fixture.issuer_key_id), expires);
  assert.equal(certificate, fixture.certificate);
  assert.equal(authorityKey(authority), fixture.authority);

  const bytes = Buffer.from(certificate, "base64");
  const signed = Buffer.concat([
    Buffer.from("moss-fast-relay-cert/v1\0"),
    Buffer.from(fixture.relay, "hex"),
    Buffer.from(fixture.issuer_key_id, "hex"),
    bytes.subarray(0, 8),
  ]);
  assert.equal(bytes.readBigUInt64BE(0), BigInt(fixture.expires_unix));
  assert.ok(verify(null, signed, createPublicKey(authority), bytes.subarray(8)));
});

test("only a node id and a token key id of 32 bytes are certified", () => {
  const keyId = fromHex(fixture.issuer_key_id);
  assert.throws(() => certifyFastRelay(authority, "abcd", keyId, expires), /relay node id/);
  assert.throws(() => certifyFastRelay(authority, fixture.relay, keyId.subarray(1), expires), /token key id/);
});
