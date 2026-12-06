// The fast-token issuer against the bytes its clients and fast relays use:
// the RFC 9578 vector, the Mosh+ certificate vectors of mosh-core, and a
// refill request mosh-core built (test/fixtures/fast-token-request.json).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { createApp } from "../src/app.ts";
import { PlusIssuer, provesDevice } from "../src/plus-proof.ts";
import { SqliteStore } from "../src/sqlite-store.ts";
import { fromHex, toHex, TokenIssuer } from "../src/tokens.ts";

const DAY = 86_400_000;
const fixture = (path: string) => JSON.parse(readFileSync(new URL(path, import.meta.url), "utf8"));
const rfc = fixture("../../mosh-core/tests/fixtures/rfc9578-type2-vector.json");
const refill = fixture("fixtures/fast-token-request.json");
const linked = fixture("../../mosh-core/tests/fixtures/fast-token-linked-delegation.json");

function rfcIssuer(): Promise<TokenIssuer> {
  const pem: string = rfc.skI_pem;
  return TokenIssuer.fromPkcs8(Uint8Array.from(Buffer.from(pem.replace(/-----[^-]+-----|\s/g, ""), "base64")));
}

/** The service with fast tokens on, at `now`, allowing `perDay` tokens per account. */
async function issuer({ now = refill.now_ms, perDay = 60 } = {}) {
  let at: number = now;
  const fastTokens = {
    tokens: await rfcIssuer(),
    plus: await PlusIssuer.create(refill.plus_issuer_key, false),
    perDay,
  };
  const app = createApp({
    store: new SqliteStore(":memory:"),
    pushers: {},
    clientIp: () => "198.51.100.7",
    fastTokens,
    now: () => at,
  });
  const ask = (body: object) =>
    app.request("/v1/fast-tokens", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
  return { ask, advance: (ms: number) => { at += ms; } };
}

test("the issuer signs the RFC 9578 request into the RFC's response under the RFC's key", async () => {
  const tokens = await rfcIssuer();
  assert.equal(toHex(tokens.encodedKey), rfc.pkI);
  const request = fromHex(rfc.token_request);
  assert.ok(tokens.accepts(request));
  assert.equal(toHex(tokens.issue(request) ?? new Uint8Array()), rfc.token_response);
});

test("a Mosh+ device's refill is answered with a blind signature per request", async () => {
  const { ask } = await issuer();
  const response = await ask(refill.request);
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { responses: refill.responses });
});

test("a refill another device signed, or for other requests, is refused", async () => {
  const { ask } = await issuer();
  const forged = { ...refill.request, signature: "00".repeat(64) };
  assert.equal((await ask(forged)).status, 403);
  const swapped = { ...refill.request, requests: refill.request.requests.slice(1) };
  assert.equal((await ask(swapped)).status, 403, "the signature covers the whole batch");
  const foreign = { ...refill.request, delegation: { ...refill.request.delegation, root: "ab".repeat(32) } };
  assert.equal((await ask(foreign)).status, 403);
});

test("a certificate past its expiry or of another issuer buys no tokens", async () => {
  const expired = await issuer({ now: refill.request.certificate.expires_at_ms });
  assert.equal((await expired.ask(refill.request)).status, 403);
  const { ask } = await issuer();
  const other = { ...refill.request.certificate, signature_b64: fixture("../../mosh-core/tests/fixtures/plus-public-vector.json").signature };
  assert.equal((await ask({ ...refill.request, certificate: other })).status, 403);
});

test("an account takes a day's tokens at most, and more the next day", async () => {
  const { ask, advance } = await issuer({ perDay: refill.request.requests.length + 1 });
  assert.equal((await ask(refill.request)).status, 200);
  const again = await ask(refill.request);
  assert.equal(again.status, 200, "a batch whose answer was lost costs nothing again");
  assert.deepEqual(await again.json(), { responses: refill.responses });

  const other = refill.second_request;
  assert.equal((await ask(other)).status, 429, "a second batch past the day's tokens");
  advance(DAY);
  assert.equal((await ask(other)).status, 200);
});

test("a request for another token key is refused before any check", async () => {
  const { ask } = await issuer();
  const request = fromHex(rfc.token_request);
  request[2] = (request[2] ?? 0) ^ 1;
  const body = { ...refill.request, requests: [Buffer.from(request).toString("base64")] };
  assert.equal((await ask(body)).status, 400);
});

test("a refill larger than any batch is turned away before it is read", async () => {
  const { ask } = await issuer();
  const huge = { ...refill.request, requests: ["A".repeat(1 << 20)] };
  assert.equal((await ask(huge)).status, 413);
});

test("mosh-core's Mosh+ certificates verify, on devnet and on mainnet", async () => {
  for (const [file, mainnet] of [["plus-public-vector.json", false], ["plus-mainnet-public-vector.json", true]] as const) {
    const vector = fixture(`../../mosh-core/tests/fixtures/${file}`);
    const plus = await PlusIssuer.create(vector.public_key, mainnet);
    const until = Number(vector.expires_at_ms ?? 1_800_057_600_000);
    const certificate = {
      account_id: "ab".repeat(32),
      expires_at_ms: until,
      signature_b64: vector.signature,
      ...(mainnet ? { mainnet: { issuer_key_id: vector.key_id, valid_from_ms: Number(vector.valid_from_ms) } } : {}),
    };
    assert.ok(await plus.current(certificate, until - DAY), file);
    assert.equal(await plus.current(certificate, until), false, `${file} past expiry`);
    const other = await PlusIssuer.create(vector.public_key, !mainnet);
    assert.equal(await other.current(certificate, until - DAY), false, `${file} on the other network`);
  }
});

test("a linked device proves itself through its delegation from the account", async () => {
  const { delegation, digest, signature } = linked;
  assert.ok(await provesDevice(delegation.root, delegation, fromHex(digest), signature));
  const broken = { ...delegation, delegations: [{ ...delegation.delegations[0], signature: "00".repeat(64) }] };
  assert.equal(await provesDevice(delegation.root, broken, fromHex(digest), signature), false);
  assert.equal(await provesDevice(delegation.root, { ...delegation, delegations: [] }, fromHex(digest), signature), false);
});
