// What a fast-token refill must prove (mosh-core/src/plus/fast_wallet.rs):
// a Mosh+ certificate current now, signed by the pinned Mosh+ issuer with
// partially blind RSA (ADR 0046/0047), and that the device asking holds a
// delegation from that certificate's account and signed this batch. A
// certificate alone proves nothing: peers receive it with every badge.
import { RSAPBSSA } from "@cloudflare/blindrsa-ts";
import { concat, fromHex, toHex, type Bytes } from "./tokens.ts";

const DAY_MS = 86_400_000;
const ACCOUNT = /^[0-9a-f]{64}$/;
const SIGNATURE = /^[0-9a-f]{128}$/;
const MAX_DELEGATIONS = 32;
const text = new TextEncoder();
const certificates = RSAPBSSA.SHA384.PSS.Deterministic();

export interface Certificate {
  account_id: string;
  expires_at_ms: number;
  signature_b64: string;
  mainnet?: { issuer_key_id: string; valid_from_ms: number };
}

export interface Delegation {
  root: string;
  delegations: { key: string; signature: string }[];
}

/** The pinned Mosh+ issuer: its key, and for mainnet the key id certificates name. */
export class PlusIssuer {
  private readonly key: CryptoKey;
  private readonly mainnetKeyId: string | undefined;

  private constructor(key: CryptoKey, mainnetKeyId: string | undefined) {
    this.key = key;
    this.mainnetKeyId = mainnetKeyId;
  }

  /** `publicKeyB64` is the SPKI the app pins as MOSH_PLUS_ISSUER_KEY. */
  static async create(publicKeyB64: string, mainnet: boolean): Promise<PlusIssuer> {
    const der = Uint8Array.from(atob(publicKeyB64), (c) => c.charCodeAt(0));
    const key = await crypto.subtle.importKey(
      "spki", der, { name: "RSA-PSS", hash: "SHA-384" }, true, ["verify"],
    );
    const keyId = mainnet ? toHex(await sha256(text.encode(publicKeyB64))) : undefined;
    return new PlusIssuer(key, keyId);
  }

  /** Whether `certificate` is this issuer's and covers `now`. */
  async current(certificate: Certificate, now: number): Promise<boolean> {
    const { account_id: account, expires_at_ms: until, mainnet } = certificate;
    if (!ACCOUNT.test(account) || !isDay(until) || until <= now) return false;
    if (Boolean(mainnet) !== Boolean(this.mainnetKeyId)) return false;
    if (mainnet) {
      const from = mainnet.valid_from_ms;
      const days = (until - from) / DAY_MS;
      if (mainnet.issuer_key_id !== this.mainnetKeyId || !isDay(from) || from > now || days < 30 || days > 31) {
        return false;
      }
    }
    const metadata = mainnet
      ? `mosh-plus-mainnet-v1\0mosh-plus-supporter-30d\0${mainnet.issuer_key_id}\0${mainnet.valid_from_ms}\0${until}`
      : `mosh-plus-devnet-v1\0mosh-plus-30d\0${until}`;
    const signature = Uint8Array.from(atob(certificate.signature_b64), (c) => c.charCodeAt(0));
    const message = text.encode(`mosh-plus-subject-v1\0${account}`);
    return certificates
      .verify(this.key, signature, message, text.encode(metadata))
      .catch(() => false);
  }
}

/**
 * Whether the device that `delegation` ends at belongs to `account` and
 * signed `digest` for a fast-token refill. The bytes match
 * mosh-core/src/device_link/account_certificate.rs.
 */
export async function provesDevice(
  account: string,
  delegation: Delegation,
  digest: Bytes,
  signature: string,
): Promise<boolean> {
  const { root, delegations } = delegation;
  if (root !== account || !Array.isArray(delegations) || delegations.length > MAX_DELEGATIONS) {
    return false;
  }
  let signer = root;
  const seen = new Set([root]);
  for (const [index, { key, signature: link }] of delegations.entries()) {
    if (!ACCOUNT.test(key) || seen.has(key)) return false;
    seen.add(key);
    const input = JSON.stringify([root, delegations.slice(0, index).map((d) => ({ key: d.key, signature: d.signature })), key]);
    if (!(await verifyEd25519(signer, text.encode(`mosh-account-delegation-v1\0${input}`), link))) {
      return false;
    }
    signer = key;
  }
  return verifyEd25519(signer, concat(text.encode("mosh-fast-tokens-v1\0"), digest), signature);
}

async function verifyEd25519(publicKey: string, message: Bytes, signature: string): Promise<boolean> {
  if (!ACCOUNT.test(publicKey) || typeof signature !== "string" || !SIGNATURE.test(signature)) return false;
  try {
    const key = await crypto.subtle.importKey("raw", fromHex(publicKey), { name: "Ed25519" }, false, ["verify"]);
    return await crypto.subtle.verify({ name: "Ed25519" }, key, fromHex(signature), message);
  } catch {
    return false;
  }
}

function isDay(ms: unknown): ms is number {
  return Number.isSafeInteger(ms) && (ms as number) > 0 && (ms as number) % DAY_MS === 0;
}

export async function sha256(bytes: Bytes): Promise<Bytes> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
}
