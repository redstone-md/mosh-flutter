// Request wakes (ADR 0056, "Waking an owner phone"). A contact address's
// link carries a request handle: the base64url SHA-256 of a label and the
// request secret, which every device of the account derives from the
// address. A phone joins the handle with its own secret and the request
// secret, so only the account's devices can; anyone holding the link may
// ask for a wake, which reaches every Android phone that joined. A reset
// revokes the old handle for good, from whichever device holds its secret.
//
//   PUT    /v1/devices/:handle/request  Bearer secret, {secret} -> 204 | 410 revoked
//   DELETE /v1/devices/:handle/request  Bearer secret           -> 204
//   POST   /v1/requests/revoke          {secret}                -> 204
import type { Context, Hono } from "hono";
import { json, owned, TOKEN } from "./http.ts";
import { base64url } from "./jwt.ts";
import { RateLimit } from "./limits.ts";
import type { Pushers, PushResult } from "./push.ts";
import type { Device, DeviceStore, FcmDevice } from "./store.ts";

const LABEL = "mosh-wake-request-v1";
const MINUTE = 60_000;
/** More phones than one account links are not woken. */
const MEMBERS_MAX = 16;

/** The request handle of a request secret: what the address's link shows. */
export async function requestHandle(secret: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(LABEL + secret));
  return base64url(new Uint8Array(digest));
}

/** The request secret in a body, if it has the shape of one. */
function secretOf(body: Record<string, unknown>): string | undefined {
  return typeof body.secret === "string" && TOKEN.test(body.secret) ? body.secret : undefined;
}

type Waking = FcmDevice & { fcm: string };

/** Phones with an FCM token; iOS has no request wakes, so an iPhone gets none. */
function wakeable(device: Device): device is Waking {
  return device.platform === "fcm" && device.fcm !== null;
}

export interface RequestOptions {
  store: DeviceStore;
  pushers: Pushers;
  clientIp: (c: Context) => string;
  now: () => number;
}

/** Adds the join and revoke routes; returns what answers a request wake. */
export function addRequestRoutes(app: Hono, { store, pushers, clientIp, now }: RequestOptions) {
  // A woken phone hosts the address for a while and takes every request
  // that arrives meanwhile, so a link holder gains nothing from more.
  const burst = new RateLimit(1, 2 * MINUTE, now);
  const hourly = new RateLimit(10, 60 * MINUTE, now);
  const revocations = new RateLimit(30, 60 * MINUTE, now);

  app.put("/v1/devices/:handle/request", async (c) => {
    const device = await owned(c, store);
    if (!device) return c.json({ error: "unknown handle or wrong secret" }, 401);
    const secret = secretOf(await json(c));
    if (!secret) return c.json({ error: "invalid request secret" }, 400);
    const handle = await requestHandle(secret);
    if (await store.revoked(handle)) return c.json({ error: "the address was reset" }, 410);
    await store.joinRequest(device.handle, handle);
    return c.body(null, 204);
  });

  app.delete("/v1/devices/:handle/request", async (c) => {
    const device = await owned(c, store);
    if (!device) return c.json({ error: "unknown handle or wrong secret" }, 401);
    await store.joinRequest(device.handle, null);
    return c.body(null, 204);
  });

  app.post("/v1/requests/revoke", async (c) => {
    const secret = secretOf(await json(c));
    if (!secret) return c.json({ error: "invalid request secret" }, 400);
    if (!revocations.allow(clientIp(c))) return c.json({ error: "too many revocations" }, 429);
    await store.revokeRequest(await requestHandle(secret));
    return c.body(null, 204);
  });

  /** Wakes the phones under `handle`; only a delivered push spends the handle's slots. */
  return async function wakeRequest(c: Context, handle: string): Promise<Response> {
    const phones = (await store.requestMembers(handle, MEMBERS_MAX)).filter(wakeable);
    if (phones.length === 0) return c.json({ error: "nothing to wake" }, 404);
    const refundBurst = burst.allow(handle);
    if (!refundBurst) return c.json({ error: "woken recently" }, 429);
    const refundHour = hourly.allow(handle);
    if (!refundHour) {
      refundBurst();
      return c.json({ error: "woken recently" }, 429);
    }
    const results = await Promise.all(phones.map((phone) => push(phone)));
    if (results.includes("sent")) return c.body(null, 202);
    refundBurst();
    refundHour();
    if (results.every((result) => result === "gone")) return c.json({ error: "nothing to wake" }, 404);
    return c.json({ error: "the push service did not take the push" }, 502);
  };

  async function push(phone: Waking): Promise<PushResult> {
    const result = (await pushers.fcm?.send(phone, phone.fcm, { kind: "request" })) ?? "failed";
    if (result === "gone") await store.forgetToken(phone.handle, phone.fcm);
    return result;
  }
}
