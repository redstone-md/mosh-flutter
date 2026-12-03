import assert from "node:assert/strict";
import { test } from "node:test";
import { APNS, FCM, service, VOIP } from "./service.ts";

// Each chat with new texts wakes the phone; the limit only stops a flood.
test("message wakes reach the alert token up to thirty a minute", async () => {
  const { apple, register, wake, advance } = service();
  const { handle } = await register();

  for (let i = 0; i < 30; i++) assert.equal((await wake(handle, "message")).status, 202);
  assert.equal((await wake(handle, "message")).status, 429);
  advance(60_000);
  assert.equal((await wake(handle, "message")).status, 202);

  assert.equal(apple.sent.length, 31);
  assert.deepEqual(apple.sent[0], { token: APNS, wake: { kind: "message" } });
});

test("a message wake carries its sealed preview, up to what one push holds", async () => {
  const { apple, register, wake } = service();
  const { handle } = await register();

  assert.equal((await wake(handle, "message", { preview: "sealed-text_1" })).status, 202);
  assert.equal((await wake(handle, "message", { preview: "x".repeat(3801) })).status, 400);
  assert.equal((await wake(handle, "message", { preview: "not base64url" })).status, 400);

  assert.deepEqual(apple.sent, [{ token: APNS, wake: { kind: "message", preview: "sealed-text_1" } }]);
});

test("a call wake carries its call id to the VoIP token on its own limit", async () => {
  const { apple, register, wake, advance } = service();
  const { handle } = await register();
  await wake(handle, "message");

  assert.equal((await wake(handle, "call", { call: "c-1" })).status, 202);
  assert.equal((await wake(handle, "call", { call: "c-1" })).status, 429);
  advance(10_000);
  assert.equal((await wake(handle, "call", { call: "c-1" })).status, 202);

  assert.deepEqual(apple.sent.slice(1), [
    { token: VOIP, wake: { kind: "call", call: "c-1" } },
    { token: VOIP, wake: { kind: "call", call: "c-1" } },
  ]);
});

test("nothing is pushed for an unknown handle or a kind the phone has no token for", async () => {
  const { apple, register, wake } = service();
  const { handle } = await register({ apns: APNS });

  assert.equal((await wake("x".repeat(43), "message")).status, 404);
  assert.equal((await wake(handle, "call", { call: "c-1" })).status, 404);
  assert.deepEqual(apple.sent, []);
});

test("only the secret's holder can change or remove a device", async () => {
  const { apple, call, register, wake } = service();
  const { handle, secret } = await register({ apns: APNS });
  const path = `/v1/devices/${handle}`;

  assert.equal((await call("PUT", path, { environment: "production", voip: VOIP }, "wrong")).status, 401);
  assert.equal((await call("PUT", path, { environment: "production", voip: VOIP }, secret)).status, 204);
  assert.equal((await wake(handle, "call", { call: "c-1" })).status, 202);
  assert.equal(apple.sent[0]?.token, VOIP);

  assert.equal((await call("DELETE", path, undefined, "wrong")).status, 401);
  assert.equal((await call("DELETE", path, undefined, secret)).status, 204);
  assert.equal((await wake(handle, "message")).status, 404);
});

test("a token Apple calls dead is forgotten", async () => {
  const { apple, register, wake, advance } = service();
  const { handle } = await register();
  apple.result = "gone";

  assert.equal((await wake(handle, "message")).status, 404);
  advance(60_000);
  assert.equal((await wake(handle, "message")).status, 404);
  assert.equal((await wake(handle, "call", { call: "c-1" })).status, 404);
  assert.equal(apple.sent.length, 2, "the VoIP token was dead too after its own push");
});

test("a push Apple refuses is reported as a gateway failure and may be retried at once", async () => {
  const { apple, register, wake } = service();
  const { handle } = await register();
  apple.result = "failed";
  assert.equal((await wake(handle, "message")).status, 502);

  apple.result = "sent";
  assert.equal((await wake(handle, "message")).status, 202);
});

test("malformed registrations and wakes are refused", async () => {
  const { call, register, wake } = service();
  const { handle } = await register();
  for (const body of [
    { environment: "production" },
    { environment: "staging", apns: APNS },
    { environment: "production", apns: "not-hex" },
    { environment: "production", apns: APNS, voip: 7 },
  ]) {
    assert.equal((await call("POST", "/v1/devices", body)).status, 400, JSON.stringify(body));
  }
  assert.equal((await wake(handle, "call")).status, 400, "a call needs its id");
  assert.equal((await wake(handle, "ring")).status, 400);
  assert.equal((await wake("short", "message")).status, 400);
});

test("one address cannot register more than ten devices an hour", async () => {
  const { call, register } = service();
  for (let i = 0; i < 10; i++) await register();
  const response = await call("POST", "/v1/devices", { environment: "production", apns: APNS });
  assert.equal(response.status, 429);
});

// An Android phone gives one FCM token for both kinds, on the same limits.
test("an Android phone registers its FCM token and is woken through Firebase", async () => {
  const { apple, google, register, wake, advance } = service();
  const { handle } = await register({ fcm: FCM });

  assert.equal((await wake(handle, "message", { preview: "sealed" })).status, 202);
  assert.equal((await wake(handle, "call", { call: "c-1" })).status, 202);
  assert.equal((await wake(handle, "call", { call: "c-1" })).status, 429);
  advance(10_000);
  assert.equal((await wake(handle, "call", { call: "c-1" })).status, 202);

  assert.deepEqual(apple.sent, []);
  assert.deepEqual(google.sent.map(({ token }) => token), [FCM, FCM, FCM]);
  assert.deepEqual(google.sent[0]?.wake, { kind: "message", preview: "sealed" });
});

test("an FCM token Firebase calls dead is forgotten", async () => {
  const { google, register, wake } = service();
  const { handle } = await register({ fcm: FCM });
  google.result = "gone";

  assert.equal((await wake(handle, "message")).status, 404);
  assert.equal((await wake(handle, "call", { call: "c-1" })).status, 404);
  assert.equal(google.sent.length, 1);
});

test("a phone may move from Apple tokens to an FCM token under the same handle", async () => {
  const { google, call, register, wake } = service();
  const { handle, secret } = await register();

  assert.equal((await call("PUT", `/v1/devices/${handle}`, { fcm: FCM }, secret)).status, 204);
  assert.equal((await wake(handle, "message")).status, 202);
  assert.equal(google.sent[0]?.token, FCM);
});

test("FCM registrations are refused by a host without a Firebase key, and malformed ones always", async () => {
  const { call } = service({ fcm: false });
  assert.equal((await call("POST", "/v1/devices", { fcm: FCM })).status, 400);

  const withFcm = service();
  for (const body of [{ fcm: "short" }, { fcm: "has:a colon_and_more" }, { fcm: FCM, environment: "production" }, { fcm: 7 }]) {
    assert.equal((await withFcm.call("POST", "/v1/devices", body)).status, 400, JSON.stringify(body));
  }
});
