// The issuer of fast-relay tokens: Privacy Pass, publicly verifiable token
// type 2 of RFC 9578 (blind RSA, 2048-bit, RSASSA-PSS with SHA-384). It
// signs blinded messages, so it never sees the token a fast relay later
// redeems, and cannot tell which account that token was issued to.
//
// The blind signature is the raw RSA private operation (RSASP1), done by
// OpenSSL: constant-time, with blinding and a fault check of its own, and
// fast enough that a batch does not hold up the service.
import { constants, createPrivateKey, createPublicKey, privateDecrypt, type KeyObject } from "node:crypto";

const TOKEN_TYPE = 0x0002;
const KEY_BYTES = 256;
/** token_type (2) || truncated_token_key_id (1) || blinded_msg. */
const REQUEST_BYTES = 3 + KEY_BYTES;

// The Issuer Public Key of RFC 9578 §8.2.2 names RSASSA-PSS with SHA-384,
// MGF1 with SHA-384 and a 48-byte salt: these bytes precede the RSA key,
// which follows as in a plain SubjectPublicKeyInfo after its first 19 bytes.
const ENCODED_KEY_HEAD = fromHex(
  "30820152303d06092a864886f70d01010a3030a00d300b0609608648016503040202" +
    "a11a301806092a864886f70d010108300b0609608648016503040202a203020130",
);
const PLAIN_KEY_HEAD = 19;
const PLAIN_KEY_BYTES = 294;

/** Bytes Web Crypto takes: backed by a plain ArrayBuffer. */
export type Bytes = Uint8Array<ArrayBuffer>;

export class TokenIssuer {
  private readonly privateKey: KeyObject;
  /** The Issuer Public Key, as clients and fast relays pin it. */
  readonly encodedKey: Bytes;
  /** SHA-256 of the encoded key: the key id every token carries. */
  readonly keyId: Bytes;

  private constructor(privateKey: KeyObject, encodedKey: Bytes, keyId: Bytes) {
    this.privateKey = privateKey;
    this.encodedKey = encodedKey;
    this.keyId = keyId;
  }

  /** The issuer of an RSA-2048 key in PKCS #8 DER. */
  static async fromPkcs8(der: Uint8Array): Promise<TokenIssuer> {
    const privateKey = createPrivateKey({ key: Buffer.from(der), format: "der", type: "pkcs8" });
    const plain = createPublicKey(privateKey).export({ type: "spki", format: "der" });
    if (privateKey.asymmetricKeyType !== "rsa" || plain.length !== PLAIN_KEY_BYTES) {
      throw new Error("the fast token key must be RSA-2048");
    }
    const encodedKey = concat(ENCODED_KEY_HEAD, plain.subarray(PLAIN_KEY_HEAD));
    const keyId = new Uint8Array(await crypto.subtle.digest("SHA-256", encodedKey));
    return new TokenIssuer(privateKey, encodedKey, keyId);
  }

  /** Whether `request` is a TokenRequest for this key. */
  accepts(request: Uint8Array): boolean {
    const type = ((request[0] ?? 0) << 8) | (request[1] ?? 0);
    return request.length === REQUEST_BYTES && type === TOKEN_TYPE && request[2] === this.keyId[31];
  }

  /**
   * Answers a request this key `accepts` with its TokenResponse, the blind
   * signature; undefined for a blinded message outside the key's range.
   */
  issue(request: Uint8Array): Uint8Array | undefined {
    try {
      const blinded = request.subarray(3);
      return new Uint8Array(privateDecrypt({ key: this.privateKey, padding: constants.RSA_NO_PADDING }, blinded));
    } catch {
      return undefined;
    }
  }
}

export function fromHex(text: string): Bytes {
  return Uint8Array.from(text.match(/../g) ?? [], (byte) => parseInt(byte, 16));
}

export function toHex(bytes: Uint8Array): string {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

export function concat(...parts: Uint8Array[]): Bytes {
  const joined = new Uint8Array(parts.reduce((size, part) => size + part.length, 0));
  let at = 0;
  for (const part of parts) {
    joined.set(part, at);
    at += part.length;
  }
  return joined;
}
