import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { after, test } from "node:test";
import { SqliteStore } from "../src/sqlite-store.ts";
import type { DeviceHandle, RequestHandle } from "../src/store.ts";

const IPHONE = "iphone" as DeviceHandle;
const ANDROID = "android" as DeviceHandle;
const REQUEST = "request" as RequestHandle;
const NEXT = "next" as RequestHandle;

// The deployed service's file predates FCM; its iPhones must keep working.
test("a file from before FCM keeps its devices and takes FCM ones", async () => {
  const dir = mkdtempSync(join(tmpdir(), "mosh-wake-"));
  after(() => rmSync(dir, { recursive: true, force: true }));
  const path = join(dir, "wake.sqlite");
  const old = new DatabaseSync(path);
  old.exec(`CREATE TABLE devices (handle TEXT PRIMARY KEY, secret_hash TEXT NOT NULL, apns TEXT, voip TEXT,
    environment TEXT NOT NULL) STRICT`);
  old.prepare("INSERT INTO devices VALUES (?, ?, ?, ?, ?)").run("iphone", "hash", "aa", null, "sandbox");
  old.close();

  const store = new SqliteStore(path);
  await store.put({ handle: ANDROID, secretHash: "hash", platform: "fcm", fcm: "tok" });

  assert.deepEqual(await store.get(IPHONE), {
    handle: IPHONE, secretHash: "hash", platform: "apple", apns: "aa", voip: null, environment: "sandbox",
  });
  assert.deepEqual(await store.get(ANDROID), { handle: ANDROID, secretHash: "hash", platform: "fcm", fcm: "tok" });
  await store.forgetToken(ANDROID, "tok");
  assert.deepEqual(await store.get(ANDROID), { handle: ANDROID, secretHash: "hash", platform: "fcm", fcm: null });
});

// The deployed file of 0.31.0 has FCM but no request handles.
test("a file from before request wakes keeps its devices, and they may join one", async () => {
  const dir = mkdtempSync(join(tmpdir(), "mosh-wake-"));
  after(() => rmSync(dir, { recursive: true, force: true }));
  const path = join(dir, "wake.sqlite");
  const old = new DatabaseSync(path);
  old.exec(`CREATE TABLE devices (handle TEXT PRIMARY KEY, secret_hash TEXT NOT NULL,
    platform TEXT NOT NULL CHECK (platform IN ('apple', 'fcm')), apns TEXT, voip TEXT, environment TEXT, fcm TEXT) STRICT`);
  old.prepare("INSERT INTO devices (handle, secret_hash, platform, fcm) VALUES (?, ?, 'fcm', ?)").run("android", "hash", "tok");
  old.close();

  const store = new SqliteStore(path);
  await store.joinRequest(ANDROID, REQUEST);
  await store.put({ handle: ANDROID, secretHash: "hash", platform: "fcm", fcm: "new-tok" });

  assert.deepEqual(await store.requestMembers(REQUEST, 16), [
    { handle: ANDROID, secretHash: "hash", platform: "fcm", fcm: "new-tok" },
  ]);
  await store.rotateRequest(REQUEST, NEXT);
  const reopened = new SqliteStore(path);
  assert.deepEqual(await reopened.requestMembers(REQUEST, 16), []);
  assert.equal((await reopened.requestMembers(NEXT, 16)).length, 1);
  assert.equal(await reopened.retiredInto(REQUEST), NEXT);
});
