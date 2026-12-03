// The wake service's HTTP API on web-standard Request/Response, so the same
// app runs under Node now and in a worker later.
//
//   POST   /v1/devices          {apns?, voip?, environment} | {fcm} -> 201 {handle, secret}
//   PUT    /v1/devices/:handle  Bearer secret, same body           -> 204
//   DELETE /v1/devices/:handle  Bearer secret               -> 204
//   POST   /v1/wake             {handle, kind, call?, preview?} -> 202 | 404 | 429 | 502
//
// The phone keeps the secret and shares only the handle with its contacts.
// A "request" wake's handle is a contact address's request handle, which
// reaches every phone that joined it (requests.ts).
import { Hono, type Context } from "hono";
import { json, owned, parseDeviceHandle, parseRequestHandle, sha256 } from "./http.ts";
import { allowAll, RateLimit, type Count } from "./limits.ts";
import { base64url } from "./jwt.ts";
import { pushFor, sendWake, type Pushers, type Wake } from "./push.ts";
import { addRequestRoutes } from "./requests.ts";
import type { Device, DeviceHandle, DeviceStore, RequestHandle, Tokens } from "./store.ts";

export interface AppOptions {
  store: DeviceStore;
  pushers: Pushers;
  /** The caller's address, for per-address limits; never stored. */
  clientIp: (c: Context) => string;
  now?: () => number;
}

const MINUTE = 60_000;

export function createApp({ store, pushers, clientIp, now = Date.now }: AppOptions): Hono {
  const registrations = new RateLimit(10, 60 * MINUTE, now);
  const app = new Hono();
  addWakeRoute(app, { store, pushers, clientIp, now });
  addRequestRoutes(app, { store, clientIp, now });

  app.post("/v1/devices", async (c) => {
    const tokens = parseTokens(await json(c), pushers);
    if (!tokens) return c.json({ error: "invalid tokens" }, 400);
    if (!registrations.allow(clientIp(c))) return c.json({ error: "too many registrations" }, 429);
    const handle = randomToken() as DeviceHandle;
    const secret = randomToken();
    await store.put({ handle, secretHash: await sha256(secret), ...tokens });
    return c.json({ handle, secret }, 201);
  });

  app.put("/v1/devices/:handle", async (c) => {
    const device = await owned(c, store);
    if (!device) return c.json({ error: "unknown handle or wrong secret" }, 401);
    const tokens = parseTokens(await json(c), pushers);
    if (!tokens) return c.json({ error: "invalid tokens" }, 400);
    await store.put({ handle: device.handle, secretHash: device.secretHash, ...tokens });
    return c.body(null, 204);
  });

  app.delete("/v1/devices/:handle", async (c) => {
    const device = await owned(c, store);
    if (!device) return c.json({ error: "unknown handle or wrong secret" }, 401);
    await store.delete(device.handle);
    return c.body(null, 204);
  });

  return app;
}

/** `POST /v1/wake`: one push to the device under the handle, or to each phone under a request handle. */
function addWakeRoute(app: Hono, { store, pushers, clientIp, now }: Required<AppOptions>): void {
  const wakesPerAddress = new RateLimit(120, MINUTE, now);
  const messages = new RateLimit(30, MINUTE, now);
  const calls = new RateLimit(1, 10_000, now);
  const requests = [new RateLimit(1, 2 * MINUTE, now), new RateLimit(10, 60 * MINUTE, now)];
  const requestsPerCaller = new RateLimit(2, 60 * MINUTE, now);
  // Per handle. Each chat with new texts wakes the phone with their
  // preview, at most every 10 s, so a phone takes bursts; the limit only
  // stops a contact flooding it. A ringing call is re-sent with its offer,
  // so it may wake every 10 s. A request handle is public in its address's
  // link, and a woken phone hosts the address for a while and takes every
  // request that arrives meanwhile, so a link holder gains nothing from more;
  // each caller gets a small share of the handle's wakes, so one link holder
  // cannot spend them all.
  const wakeLimits: Record<Wake["kind"], (handle: string, caller: string) => Count[]> = {
    message: (handle) => [[messages, handle]],
    call: (handle) => [[calls, handle]],
    request: (handle, caller) => [
      ...requests.map((limit): Count => [limit, handle]),
      [requestsPerCaller, `${caller} ${handle}`],
    ],
  };
  app.post("/v1/wake", async (c) => {
    const request = parseWake(await json(c));
    if (!request) return c.json({ error: "invalid wake" }, 400);
    const caller = clientIp(c);
    if (!wakesPerAddress.allow(caller)) return c.json({ error: "too many wakes" }, 429);
    const { to, wake } = request;
    const pushes = (await devicesFor(store, to)).flatMap((device) => pushFor(device, wake) ?? []);
    if (pushes.length === 0) return c.json({ error: "nothing to wake" }, 404);
    const refund = allowAll(wakeLimits[wake.kind]("request" in to ? to.request : to.device, caller));
    if (!refund) return c.json({ error: "woken recently" }, 429);
    const results = await Promise.all(
      pushes.map(async (push) => {
        const result = await sendWake(pushers, push);
        if (result === "gone") await store.forgetToken(push.device.handle, push.token);
        return result;
      }),
    );
    if (results.includes("sent")) return c.body(null, 202);
    // Only a delivered push spends the slot, so a sender may retry at once.
    refund();
    if (results.every((result) => result === "gone")) return c.json({ error: "nothing to wake" }, 404);
    return c.json({ error: "the push service did not take the push" }, 502);
  });
}

const HEX_TOKEN = /^[0-9a-f]{64,200}$/;
/** Firebase installation ids: 22 base64url characters today. */
const FCM_TOKEN = /^[A-Za-z0-9_-]{16,256}$/;
const CALL_ID = /^[A-Za-z0-9_-]{1,64}$/;
/** Sealed texts that still fit Apple's 4 KB push (mosh-core's PREVIEW_MAX_LEN). */
const PREVIEW = /^[A-Za-z0-9_-]{1,3800}$/;

/** An iPhone's Apple tokens or an Android phone's FCM token, for a push service this host reaches. */
function parseTokens(body: Record<string, unknown>, pushers: Pushers): Tokens | null {
  const tokens = body.fcm === undefined ? appleTokens(body) : fcmTokens(body);
  return tokens && pushers[tokens.platform] ? tokens : null;
}

function appleTokens(body: Record<string, unknown>): Tokens | null {
  const token = (value: unknown) => (typeof value === "string" && HEX_TOKEN.test(value) ? value : null);
  const apns = token(body.apns);
  const voip = token(body.voip);
  const environment = body.environment;
  if (environment !== "sandbox" && environment !== "production") return null;
  if ((body.apns !== undefined && !apns) || (body.voip !== undefined && !voip)) return null;
  if (!apns && !voip) return null;
  return { platform: "apple", apns, voip, environment };
}

function fcmTokens({ fcm, ...rest }: Record<string, unknown>): Tokens | null {
  if (typeof fcm !== "string" || !FCM_TOKEN.test(fcm) || Object.keys(rest).length > 0) return null;
  return { platform: "fcm", fcm };
}

/** More phones than one account links are not woken for a request. */
const REQUEST_MEMBERS_MAX = 16;

/** Whom a wake is for: a request wake names a request handle, any other a device's. */
type WakeTarget = { request: RequestHandle } | { device: DeviceHandle };

/** The device registered under the handle, or the phones under the request handle. */
async function devicesFor(store: DeviceStore, to: WakeTarget): Promise<Device[]> {
  if ("request" in to) return store.requestMembers(to.request, REQUEST_MEMBERS_MAX);
  const device = await store.get(to.device);
  return device ? [device] : [];
}

function parseWake(body: Record<string, unknown>): { to: WakeTarget; wake: Wake } | null {
  const { kind, call, preview } = body;
  if (kind === "request") {
    const request = parseRequestHandle(body.handle);
    return request ? { to: { request }, wake: { kind } } : null;
  }
  const device = parseDeviceHandle(body.handle);
  if (!device) return null;
  const to = { device };
  if (kind === "message" && preview === undefined) return { to, wake: { kind } };
  if (kind === "message" && typeof preview === "string" && PREVIEW.test(preview)) return { to, wake: { kind, preview } };
  if (kind === "call" && typeof call === "string" && CALL_ID.test(call)) return { to, wake: { kind, call } };
  return null;
}

function randomToken(): string {
  return base64url(crypto.getRandomValues(new Uint8Array(32)));
}
