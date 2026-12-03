// Request wakes (ADR 0056, "Waking an owner phone"). A contact address's
// link carries a request handle: the base64url SHA-256 of a label and the
// request secret, which every device of the account derives from the
// address. A phone joins the handle with its own secret and the request
// secret, so only the account's devices can; anyone holding the link may
// ask for a wake (app.ts), which reaches every Android phone that joined.
// A reset rotates the old handle onto the new one, from whichever device
// holds both secrets: its phones move over, closed ones included, and the
// old handle admits no phone again.
//
//   PUT    /v1/devices/:handle/request  Bearer secret, {secret} -> 204 | 410 retired
//   DELETE /v1/devices/:handle/request  Bearer secret           -> 204
//   POST   /v1/requests/rotate          {from, to}              -> 204 | 410 target retired
import type { Context, Hono } from "hono";
import { digest, json, owned, TOKEN } from "./http.ts";
import { base64url } from "./jwt.ts";
import { RateLimit } from "./limits.ts";
import type { DeviceStore, RequestHandle } from "./store.ts";

const LABEL = "mosh-wake-request-v1";
const HOUR = 60 * 60_000;

/** The request handle of a request secret: what the address's link shows. */
async function requestHandle(secret: string): Promise<RequestHandle> {
  return base64url(await digest(LABEL + secret)) as RequestHandle;
}

/** The request secret under `field`, if it has the shape of one. */
function secretOf(body: Record<string, unknown>, field: string): string | undefined {
  const value = body[field];
  return typeof value === "string" && TOKEN.test(value) ? value : undefined;
}

export interface RequestOptions {
  store: DeviceStore;
  clientIp: (c: Context) => string;
  now: () => number;
}

/** Adds the routes that join a phone to a request handle and rotate one. */
export function addRequestRoutes(app: Hono, { store, clientIp, now }: RequestOptions): void {
  const rotations = new RateLimit(30, HOUR, now);

  app.put("/v1/devices/:handle/request", async (c) => {
    const device = await owned(c, store);
    if (!device) return c.json({ error: "unknown handle or wrong secret" }, 401);
    const secret = secretOf(await json(c), "secret");
    if (!secret) return c.json({ error: "invalid request secret" }, 400);
    const handle = await requestHandle(secret);
    if (await store.retired(handle)) return c.json({ error: "the address was reset" }, 410);
    await store.joinRequest(device.handle, handle);
    return c.body(null, 204);
  });

  app.delete("/v1/devices/:handle/request", async (c) => {
    const device = await owned(c, store);
    if (!device) return c.json({ error: "unknown handle or wrong secret" }, 401);
    await store.joinRequest(device.handle, null);
    return c.body(null, 204);
  });

  // Knowing the old secret proves an account device. A retired handle is
  // never a target: the phones would move where no phone may join.
  app.post("/v1/requests/rotate", async (c) => {
    const body = await json(c);
    const from = secretOf(body, "from");
    const to = secretOf(body, "to");
    if (!from || !to || from === to) return c.json({ error: "invalid request secrets" }, 400);
    if (!rotations.allow(clientIp(c))) return c.json({ error: "too many rotations" }, 429);
    const target = await requestHandle(to);
    if (await store.retired(target)) return c.json({ error: "the target was reset" }, 410);
    await store.rotateRequest(await requestHandle(from), target);
    return c.body(null, 204);
  });
}
