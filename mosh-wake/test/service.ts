// The wake service on an in-memory store with stand-in push services, as
// the API tests drive it.
import assert from "node:assert/strict";
import { createApp } from "../src/app.ts";
import type { Pusher, PushResult, Wake } from "../src/push.ts";
import { SqliteStore } from "../src/sqlite-store.ts";

export const APNS = "a".repeat(64);
export const VOIP = "b".repeat(64);
export const FCM = "cYk2zV7aQ_m-0Rw1Xb8dLp";

/** A push service as the service sees it: records pushes, answers with `result`. */
export class FakePushes implements Pusher {
  sent: { token: string; wake: Wake }[] = [];
  result: PushResult = "sent";
  async send(_device: unknown, token: string, wake: Wake): Promise<PushResult> {
    this.sent.push({ token, wake });
    return this.result;
  }
}

export function service({ fcm = true } = {}) {
  let now = 1_000_000;
  const apple = new FakePushes();
  const google = new FakePushes();
  const pushers = { apple, ...(fcm ? { fcm: google } : {}) };
  const app = createApp({ store: new SqliteStore(":memory:"), pushers, clientIp: () => "198.51.100.7", now: () => now });
  const call = (method: string, path: string, body?: object, secret?: string) =>
    app.request(path, {
      method,
      headers: { "content-type": "application/json", ...(secret ? { authorization: `Bearer ${secret}` } : {}) },
      body: body ? JSON.stringify(body) : undefined,
    });
  const register = async (tokens: object = { apns: APNS, voip: VOIP }) => {
    const response = await call("POST", "/v1/devices", "fcm" in tokens ? tokens : { environment: "production", ...tokens });
    assert.equal(response.status, 201);
    return (await response.json()) as { handle: string; secret: string };
  };
  const wake = (handle: string, kind: string, extra: object = {}) =>
    call("POST", "/v1/wake", { handle, kind, ...extra });
  return { apple, google, call, register, wake, advance: (ms: number) => { now += ms; } };
}
