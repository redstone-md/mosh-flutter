// Request wakes (ADR 0056, "Waking an owner phone"). A contact address's
// link carries a request handle: the base64url SHA-256 of a label and the
// request secret, which every device of the account derives from the
// address. A phone joins the handle with its own secret and the request
// secret, so only the account's devices can; anyone holding the link may
// ask for a wake (app.ts), which reaches every Android phone that joined.
// A reset revokes the old handle for good, from whichever device holds its
// secret.
//
//   PUT    /v1/devices/:handle/request  Bearer secret, {secret} -> 204 | 410 revoked
//   DELETE /v1/devices/:handle/request  Bearer secret           -> 204
//   POST   /v1/requests/revoke          {secret}                -> 204
import type { Context, Hono } from "hono";
import { json, owned, TOKEN } from "./http.ts";
import { base64url } from "./jwt.ts";
import { RateLimit } from "./limits.ts";
import type { DeviceStore } from "./store.ts";

const LABEL = "mosh-wake-request-v1";
const HOUR = 60 * 60_000;

/** The request handle of a request secret: what the address's link shows. */
async function requestHandle(secret: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(LABEL + secret));
  return base64url(new Uint8Array(digest));
}

/** The request secret in a body, if it has the shape of one. */
function secretOf(body: Record<string, unknown>): string | undefined {
  return typeof body.secret === "string" && TOKEN.test(body.secret) ? body.secret : undefined;
}

export interface RequestOptions {
  store: DeviceStore;
  clientIp: (c: Context) => string;
  now: () => number;
}

/** Adds the routes that join a phone to a request handle and revoke one. */
export function addRequestRoutes(app: Hono, { store, clientIp, now }: RequestOptions): void {
  const revocations = new RateLimit(30, HOUR, now);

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
}
