// Request wakes (ADR 0056, "Waking an owner phone"). A contact address's
// link carries a request handle: the base64url SHA-256 of a label and the
// request secret, which every device of the account derives from the
// address. A phone joins the handle with its own secret and the request
// secret, so only the account's devices can; anyone holding the link may
// ask for a wake (app.ts), which reaches every Android phone that joined
// (addressees).
// A reset rotates the old handle onto the new one, from whichever device
// holds both secrets: its phones move over, closed ones included, and the
// old handle admits no phone. Only the handle it was rotated into may
// rotate it back, as when a merge restores the replaced address.
//
//   PUT    /v1/devices/:handle/request  Bearer secret, {secret} -> 204 | 410 retired
//   POST   /v1/requests/rotate          {from, to}              -> 204 | 410 target retired
import type { Context, Hono } from "hono";
import { digest, json, owned, parseSecret } from "./http.ts";
import { base64url } from "./jwt.ts";
import { RateLimit } from "./limits.ts";
import type { DeviceWake, Wake } from "./push.ts";
import type { Device, DeviceHandle, DeviceStore, RequestHandle } from "./store.ts";

const LABEL = "mosh-wake-request-v1";
const HOUR = 60 * 60_000;
/** More phones than one account links are not woken for a request. */
const REQUEST_MEMBERS_MAX = 16;

/** A wake asked for: a request handle's carries nothing, a device's says what it is for. */
export type WakeOrder = { request: RequestHandle } | { device: DeviceHandle; wake: DeviceWake };

/** What `order` sends, the handle its limits count under, and the devices it reaches. */
export async function addressees(
  store: DeviceStore,
  order: WakeOrder,
): Promise<{ handle: string; wake: Wake; devices: Device[] }> {
  if ("request" in order) {
    const devices = await store.requestMembers(order.request, REQUEST_MEMBERS_MAX);
    return { handle: order.request, wake: { kind: "request" }, devices };
  }
  const device = await store.get(order.device);
  return { handle: order.device, wake: order.wake, devices: device ? [device] : [] };
}

/** The request handle of a request secret: what the address's link shows. */
async function requestHandle(secret: string): Promise<RequestHandle> {
  return base64url(await digest(LABEL + secret)) as RequestHandle;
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
    const secret = parseSecret((await json(c)).secret);
    if (!secret) return c.json({ error: "invalid request secret" }, 400);
    const handle = await requestHandle(secret);
    if (await store.retiredInto(handle)) return c.json({ error: "the address was reset" }, 410);
    await store.joinRequest(device.handle, handle);
    return c.body(null, 204);
  });

  // Both handles are derived from the secrets sent, so only a device that
  // holds both names them. A retired source makes the rotation a repeat
  // from a device that missed a later reset, which changes nothing. A
  // retired target is revived only from the handle it was rotated into:
  // a merge brought its address back.
  app.post("/v1/requests/rotate", async (c) => {
    const body = await json(c);
    const from = parseSecret(body.from);
    const to = parseSecret(body.to);
    if (!from || !to || from === to) return c.json({ error: "invalid request secrets" }, 400);
    if (!rotations.allow(clientIp(c))) return c.json({ error: "too many rotations" }, 429);
    const [source, target] = await Promise.all([requestHandle(from), requestHandle(to)]);
    if (await store.retiredInto(source)) return c.body(null, 204);
    const targetInto = await store.retiredInto(target);
    if (targetInto && targetInto !== source) return c.json({ error: "the target was reset" }, 410);
    await store.rotateRequest(source, target);
    return c.body(null, 204);
  });
}
