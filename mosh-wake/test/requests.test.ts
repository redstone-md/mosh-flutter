import assert from "node:assert/strict";
import { test } from "node:test";
import { SqliteStore } from "../src/sqlite-store.ts";
import type { DeviceHandle, RequestHandle } from "../src/store.ts";
import { APNS, FCM, service, VOIP } from "./service.ts";

// Mosh-core derives both from the contact address (ADR 0056); this pins the
// same vector as its tests: the secret is bytes 0..31 in base64url.
const SECRET = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
const HANDLE = "J9VsDYAx-Euop8-PPeXQ0o4HgMFMopRIw__7rrxvXzo";
const OTHER_SECRET = "B".repeat(43);
const OTHER_HANDLE = "YbwF8xfX0H7GHVNYGrRVY0WHShLlAJrqb96-_0xISD0";

/** A registered Android phone that joined the request handle of `secret`. */
async function joinedPhone(s: ReturnType<typeof service>, secret = SECRET, fcm = FCM) {
  const device = await s.register({ fcm });
  const joined = await s.call("PUT", `/v1/devices/${device.handle}/request`, { secret }, device.secret);
  assert.equal(joined.status, 204);
  return device;
}

test("a request wake reaches every phone that joined the address, and says only that it is a request", async () => {
  const s = service();
  await joinedPhone(s, SECRET, FCM);
  await joinedPhone(s, SECRET, "second_installation_id");

  assert.equal((await s.wake(HANDLE, "request")).status, 202);

  assert.deepEqual(s.google.sent.map(({ token }) => token).sort(), [FCM, "second_installation_id"]);
  assert.deepEqual(s.google.sent.map(({ wake }) => wake), [{ kind: "request" }, { kind: "request" }]);
});

test("only the device's own secret and the address's secret join it", async () => {
  const s = service();
  const device = await s.register({ fcm: FCM });
  const path = `/v1/devices/${device.handle}/request`;

  assert.equal((await s.call("PUT", path, { secret: SECRET }, "wrong")).status, 401);
  assert.equal((await s.call("PUT", path, { secret: "short" }, device.secret)).status, 400);
  assert.equal((await s.wake(HANDLE, "request")).status, 404);
  // The handle itself is what the link shows; it is no secret.
  assert.equal((await s.call("PUT", path, { secret: HANDLE }, device.secret)).status, 204);
  assert.equal((await s.wake(HANDLE, "request")).status, 404);
});

// A public link must not drain the phone's battery.
test("a request handle is woken at most once in two minutes and ten times an hour", async () => {
  const s = service();
  await joinedPhone(s);
  const source = (i: number) => `203.0.113.${i}`;

  assert.equal((await s.wake(HANDLE, "request", {}, source(0))).status, 202);
  assert.equal((await s.wake(HANDLE, "request", {}, source(1))).status, 429);
  for (let i = 1; i < 10; i++) {
    s.advance(2 * 60_000);
    assert.equal((await s.wake(HANDLE, "request", {}, source(i))).status, 202, `wake ${i + 1}`);
  }
  s.advance(2 * 60_000);
  assert.equal((await s.wake(HANDLE, "request", {}, source(10))).status, 429, "the hour's ten are spent");
  s.advance(60 * 60_000);
  assert.equal((await s.wake(HANDLE, "request", {}, source(10))).status, 202);
  assert.equal(s.google.sent.length, 11);
});

// Anyone holding the link may ask, so one caller must not spend the wakes
// a real opener needs. An opener's first three wakes fall within 7 minutes.
test("one caller wakes a request handle at most three times an hour, and others still can", async () => {
  const s = service();
  await joinedPhone(s);
  const greedy = "203.0.113.1";

  for (let i = 0; i < 3; i++) {
    assert.equal((await s.wake(HANDLE, "request", {}, greedy)).status, 202, `wake ${i + 1}`);
    s.advance(2 * 60_000);
  }
  assert.equal((await s.wake(HANDLE, "request", {}, greedy)).status, 429, "the caller's share is spent");
  assert.equal((await s.wake(HANDLE, "request", {}, "203.0.113.2")).status, 202, "the refusal spent no handle slot");
  s.advance(60 * 60_000);
  assert.equal((await s.wake(HANDLE, "request", {}, greedy)).status, 202);
});

test("a phone joins one address at a time", async () => {
  const s = service();
  const device = await joinedPhone(s);
  const path = `/v1/devices/${device.handle}/request`;

  assert.equal((await s.call("PUT", path, { secret: OTHER_SECRET }, device.secret)).status, 204);
  assert.equal((await s.wake(HANDLE, "request")).status, 404, "moved to the other address");
  assert.equal((await s.wake(OTHER_HANDLE, "request")).status, 202);
});

/** Rotates the request handle of `from` onto that of `to`, as a reset does. */
const rotate = (s: ReturnType<typeof service>, from: string, to: string) =>
  s.call("POST", "/v1/requests/rotate", { from, to });

// A reset happens on any linked device while the phone may be closed.
test("a rotation moves every phone to the new handle and retires the old one", async () => {
  const s = service();
  const device = await joinedPhone(s);

  assert.equal((await rotate(s, SECRET, OTHER_SECRET)).status, 204);

  assert.equal((await s.wake(HANDLE, "request")).status, 404);
  assert.equal((await s.wake(OTHER_HANDLE, "request")).status, 202, "the closed phone is woken by the new link");
  const path = `/v1/devices/${device.handle}/request`;
  assert.equal((await s.call("PUT", path, { secret: SECRET }, device.secret)).status, 410);
  assert.equal((await s.call("PUT", path, { secret: OTHER_SECRET }, device.secret)).status, 204, "a phone that syncs stays");
  s.advance(2 * 60_000);
  assert.equal((await s.wake(OTHER_HANDLE, "request")).status, 202);
  assert.equal(s.google.sent.length, 2);
});

// The device acknowledges a rotation only on 204, so a repeat must not fail.
test("a repeated rotation changes nothing and still succeeds", async () => {
  const s = service();
  await joinedPhone(s);

  assert.equal((await rotate(s, SECRET, OTHER_SECRET)).status, 204);
  assert.equal((await rotate(s, SECRET, OTHER_SECRET)).status, 204);

  assert.equal((await s.wake(OTHER_HANDLE, "request")).status, 202);
});

// A merge may bring a replaced address back; its link must wake the phones
// again, closed ones included.
test("a return rotation revives the retired handle and moves the phones back", async () => {
  const s = service();
  const device = await joinedPhone(s);
  await rotate(s, SECRET, OTHER_SECRET);

  assert.equal((await rotate(s, OTHER_SECRET, SECRET)).status, 204);

  assert.equal((await s.wake(OTHER_HANDLE, "request")).status, 404);
  assert.equal((await s.wake(HANDLE, "request")).status, 202, "the restored link wakes the closed phone");
  const path = `/v1/devices/${device.handle}/request`;
  assert.equal((await s.call("PUT", path, { secret: SECRET }, device.secret)).status, 204);
  assert.equal((await s.call("PUT", path, { secret: OTHER_SECRET }, device.secret)).status, 410);
});

// The handle is derived from the `to` secret, so the handle the link shows
// names some other, fresh handle and revives nothing.
test("a rotation naming a retired handle without its secret revives nothing", async () => {
  const s = service();
  await joinedPhone(s);
  await rotate(s, SECRET, OTHER_SECRET);

  assert.equal((await rotate(s, OTHER_SECRET, HANDLE)).status, 204);

  assert.equal((await s.wake(HANDLE, "request")).status, 404);
  const late = await s.register({ fcm: "late_installation_id" });
  const join = await s.call("PUT", `/v1/devices/${late.handle}/request`, { secret: SECRET }, late.secret);
  assert.equal(join.status, 410, "the old handle stays retired");
});

// Proving both secrets is not enough: only the handle a retired one was
// rotated into may bring it back.
test("a rotation onto a retired handle from any other handle is refused", async () => {
  const s = service();
  await joinedPhone(s);
  const THIRD_SECRET = "C".repeat(43);
  await rotate(s, SECRET, OTHER_SECRET);
  await joinedPhone(s, THIRD_SECRET, "third_installation_id");

  assert.equal((await rotate(s, THIRD_SECRET, SECRET)).status, 410);

  assert.equal((await s.wake(HANDLE, "request")).status, 404, "the retired handle stays retired");
  assert.equal((await s.wake(OTHER_HANDLE, "request")).status, 202);
  const late = await s.register({ fcm: "late_installation_id" });
  const join = await s.call("PUT", `/v1/devices/${late.handle}/request`, { secret: SECRET }, late.secret);
  assert.equal(join.status, 410);
});

// A device that missed later resets may repeat an old rotation; it must not
// reopen a handle a later reset retired.
test("a repeat of a rotation whose source is retired changes nothing", async () => {
  const s = service();
  await joinedPhone(s);
  const THIRD_SECRET = "C".repeat(43);
  await rotate(s, SECRET, OTHER_SECRET);
  await rotate(s, OTHER_SECRET, THIRD_SECRET);

  assert.equal((await rotate(s, SECRET, OTHER_SECRET)).status, 204);

  assert.equal((await s.wake(OTHER_HANDLE, "request")).status, 404);
  const late = await s.register({ fcm: "late_installation_id" });
  const join = await s.call("PUT", `/v1/devices/${late.handle}/request`, { secret: OTHER_SECRET }, late.secret);
  assert.equal(join.status, 410, "the middle handle stays retired");
});

/**
 * A store slower than SQLite on this host, as a remote one is: each call of
 * the `holding` method waits until the test releases it.
 */
class HeldStore extends SqliteStore {
  holding?: "joinRequest" | "rotateRequest";
  private readonly arrivals: (() => void)[] = [];
  private arrived?: () => void;

  /** The release of the next held call, once that call has reached the store. */
  async arrival(): Promise<() => void> {
    for (;;) {
      const release = this.arrivals.shift();
      if (release) return release;
      await new Promise<void>((resolve) => { this.arrived = resolve; });
    }
  }

  override async joinRequest(handle: DeviceHandle, request: RequestHandle): Promise<boolean> {
    await this.hold("joinRequest");
    return super.joinRequest(handle, request);
  }

  override async rotateRequest(from: RequestHandle, to: RequestHandle): Promise<boolean> {
    await this.hold("rotateRequest");
    return super.rotateRequest(from, to);
  }

  private async hold(method: HeldStore["holding"]): Promise<void> {
    if (method !== this.holding) return;
    await new Promise<void>((release) => {
      this.arrivals.push(release);
      this.arrived?.();
    });
  }
}

test("a join a rotation overtakes is refused, and the old link wakes no phone", async () => {
  const store = new HeldStore(":memory:");
  const s = service({ store });
  const device = await s.register({ fcm: FCM });
  store.holding = "joinRequest";
  const join = s.call("PUT", `/v1/devices/${device.handle}/request`, { secret: SECRET }, device.secret);
  const release = await store.arrival();

  assert.equal((await rotate(s, SECRET, OTHER_SECRET)).status, 204);
  release();

  assert.equal((await join).status, 410);
  assert.equal((await s.wake(HANDLE, "request")).status, 404);
});

test("of two rotations from one handle at once, the first decides what it was rotated into", async () => {
  const store = new HeldStore(":memory:");
  const s = service({ store });
  await joinedPhone(s);
  const THIRD_SECRET = "C".repeat(43);
  store.holding = "rotateRequest";
  const first = rotate(s, SECRET, OTHER_SECRET);
  const releaseFirst = await store.arrival();
  const second = rotate(s, SECRET, THIRD_SECRET);
  const releaseSecond = await store.arrival();
  store.holding = undefined;

  releaseFirst();
  assert.equal((await first).status, 204);
  releaseSecond();
  assert.equal((await second).status, 204, "a repeat, as from a device that missed the first reset");

  assert.equal((await s.wake(OTHER_HANDLE, "request")).status, 202, "the phone is under the first target");
  assert.equal((await rotate(s, THIRD_SECRET, SECRET)).status, 410, "the second target may not bring it back");
  assert.equal((await rotate(s, OTHER_SECRET, SECRET)).status, 204);
});

test("a rotation needs both secrets, two different ones", async () => {
  const s = service();
  await joinedPhone(s);

  assert.equal((await rotate(s, SECRET, "x")).status, 400);
  assert.equal((await s.call("POST", "/v1/requests/rotate", { from: SECRET })).status, 400);
  assert.equal((await rotate(s, SECRET, SECRET)).status, 400);
  assert.equal((await s.wake(HANDLE, "request")).status, 202);
});

// iOS has no process to take the request with, so an iPhone gets only an
// alert that invites its owner to open Mosh, and a reset moves it as it
// moves an Android phone.
test("an iPhone under a request handle gets the request alert on its alert token, and a reset moves it", async () => {
  const s = service();
  const iphone = await s.register({ apns: APNS, voip: VOIP });
  await s.call("PUT", `/v1/devices/${iphone.handle}/request`, { secret: SECRET }, iphone.secret);

  assert.equal((await s.wake(HANDLE, "request")).status, 202);
  assert.equal((await rotate(s, SECRET, OTHER_SECRET)).status, 204);
  assert.equal((await s.wake(OTHER_HANDLE, "request")).status, 202);
  assert.deepEqual(s.apple.sent.map(({ token, wake }) => ({ token, wake })), [
    { token: APNS, wake: { kind: "request" } },
    { token: APNS, wake: { kind: "request" } },
  ]);
});

test("a dead FCM token under a request handle is forgotten, and a failed push spends no slot", async () => {
  const s = service();
  await joinedPhone(s);
  s.google.result = "failed";
  assert.equal((await s.wake(HANDLE, "request")).status, 502);
  s.google.result = "gone";
  assert.equal((await s.wake(HANDLE, "request")).status, 404);
  s.google.result = "sent";
  assert.equal((await s.wake(HANDLE, "request")).status, 404);
  assert.equal(s.google.sent.length, 2);
});

test("a request handle never reaches a device registered under the same text", async () => {
  const s = service();
  const device = await s.register({ fcm: FCM });

  assert.equal((await s.wake(device.handle, "request")).status, 404);
  assert.equal((await s.wake(HANDLE, "message")).status, 404);
});
