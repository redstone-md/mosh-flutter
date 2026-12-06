// `POST /v1/fast-tokens`: a Mosh+ device's batch of fast-relay tokens
// (MOSH-180). The device asks through Tor, so the service sees neither its
// address nor, once signed, which token is whose.
//
//   {certificate, delegation, signature, requests: [base64 TokenRequest]}
//     -> 200 {responses: [base64 TokenResponse]} | 400 | 403 | 413 | 429
import type { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { digest, json } from "./http.ts";
import { provesDevice, type Certificate, type Delegation, type PlusIssuer } from "./plus-proof.ts";
import { concat, toHex, type Bytes, type TokenIssuer } from "./tokens.ts";

/** The most requests one batch may hold (mosh-core's MAX_BATCH). */
const MAX_BATCH = 32;
const BASE64 = /^[A-Za-z0-9+/]+={0,2}$/;
/**
 * The largest refill body read. A full batch is about 12 KiB: 32 requests
 * of 348 base64 characters, a certificate and a delegation. Anyone may
 * ask, so a larger body is refused before it is parsed or decoded.
 */
const MAX_BODY = 32 * 1024;

export interface FastTokenOptions {
  tokens: TokenIssuer;
  plus: PlusIssuer;
  /** Tokens one account may take per UTC day. */
  perDay: number;
  now: () => number;
}

interface Refill {
  certificate: Certificate;
  delegation: Delegation;
  signature: string;
  requests: Bytes[];
}

export function addFastTokenRoute(app: Hono, { tokens, plus, perDay, now }: FastTokenOptions): void {
  const quota = new DailyQuota(perDay);
  const limit = bodyLimit({ maxSize: MAX_BODY, onError: (c) => c.json({ error: "refill too large" }, 413) });
  app.post("/v1/fast-tokens", limit, async (c) => {
    const refill = parseRefill(await json(c));
    if (!refill || !refill.requests.every((request) => tokens.accepts(request))) {
      return c.json({ error: "invalid refill" }, 400);
    }
    const at = now();
    const account = refill.certificate.account_id;
    const batch = await digest(concat(...refill.requests));
    const proven =
      (await plus.current(refill.certificate, at)) &&
      (await provesDevice(account, refill.delegation, batch, refill.signature));
    if (!proven) return c.json({ error: "no current Mosh+ for this device" }, 403);
    const responses = refill.requests.map((request) => tokens.issue(request));
    if (!responses.every((response) => response !== undefined)) return c.json({ error: "invalid refill" }, 400);
    if (!quota.spend(account, toHex(batch), at, responses.length)) {
      return c.json({ error: "daily tokens spent" }, 429);
    }
    return c.json({ responses: responses.map(toBase64) }, 200);
  });
}

function parseRefill(body: Record<string, unknown>): Refill | null {
  const { certificate, delegation, signature, requests } = body;
  if (typeof certificate !== "object" || certificate === null) return null;
  if (typeof delegation !== "object" || delegation === null || typeof signature !== "string") return null;
  if (!Array.isArray(requests) || requests.length === 0 || requests.length > MAX_BATCH) return null;
  if (!requests.every((request) => typeof request === "string" && BASE64.test(request))) return null;
  return {
    certificate: certificate as Certificate,
    delegation: delegation as Delegation,
    signature,
    requests: requests.map(fromBase64),
  };
}

function fromBase64(text: string): Bytes {
  return Uint8Array.from(atob(text), (char) => char.charCodeAt(0));
}

function toBase64(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes));
}

/**
 * Tokens issued per account and UTC day. Kept in memory and dropped when
 * the day turns, so no list of who asked outlives the day or reaches the
 * disk; a restart forgets the counts. A batch asked for again, as a device
 * does when the answer was lost, is signed again without a second charge:
 * the same blinded messages yield the same tokens.
 */
class DailyQuota {
  private readonly issued = new Map<string, number>();
  private readonly batches = new Set<string>();
  private readonly perDay: number;
  private day = -1;

  constructor(perDay: number) {
    this.perDay = perDay;
  }

  spend(account: string, batch: string, now: number, count: number): boolean {
    const day = Math.floor(now / 86_400_000);
    if (day !== this.day) {
      this.issued.clear();
      this.batches.clear();
      this.day = day;
    }
    if (this.batches.has(`${account} ${batch}`)) return true;
    const spent = this.issued.get(account) ?? 0;
    if (spent + count > this.perDay) return false;
    this.issued.set(account, spent + count);
    this.batches.add(`${account} ${batch}`);
    return true;
  }
}
