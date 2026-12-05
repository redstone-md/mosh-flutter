// What every route reads from a request: its JSON body and the device its
// secret proves.
import type { Context } from "hono";
import type { Device, DeviceHandle, DeviceStore, RequestHandle } from "./store.ts";

/** 32 random bytes in unpadded base64url: device handles and secrets, and request secrets and handles. */
const TOKEN = /^[A-Za-z0-9_-]{43}$/;

function isToken(text: unknown): text is string {
  return typeof text === "string" && TOKEN.test(text);
}

/** `text` as a device's wake handle, if it has the shape of one. */
export function parseDeviceHandle(text: unknown): DeviceHandle | undefined {
  return isToken(text) ? (text as DeviceHandle) : undefined;
}

/** `text` as a contact address's request handle, if it has the shape of one. */
export function parseRequestHandle(text: unknown): RequestHandle | undefined {
  return isToken(text) ? (text as RequestHandle) : undefined;
}

/** `text` as a request secret, if it has the shape of one. */
export function parseSecret(text: unknown): string | undefined {
  return isToken(text) ? text : undefined;
}

/** The device named in the path, if the request carries its secret. */
export async function owned(c: Context, store: DeviceStore): Promise<Device | undefined> {
  const secret = c.req.header("authorization")?.match(/^Bearer (\S+)$/)?.[1];
  const handle = parseDeviceHandle(c.req.param("handle"));
  if (!secret || !handle) return undefined;
  const device = await store.get(handle);
  if (!device) return undefined;
  return sameText(await sha256(secret), device.secretHash) ? device : undefined;
}

export async function json(c: Context): Promise<Record<string, unknown>> {
  const body: unknown = await c.req.json().catch(() => null);
  return typeof body === "object" && body !== null ? (body as Record<string, unknown>) : {};
}

/** The SHA-256 of `data`, a text as its UTF-8 bytes. */
export async function digest(data: string | Uint8Array<ArrayBuffer>): Promise<Uint8Array<ArrayBuffer>> {
  const bytes = typeof data === "string" ? new TextEncoder().encode(data) : data;
  return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
}

/** The SHA-256 of `text` in hex, as device secrets are kept. */
export async function sha256(text: string): Promise<string> {
  return Array.from(await digest(text), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** Compares two equal-length hex digests without an early exit. */
function sameText(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let difference = 0;
  for (let i = 0; i < a.length; i++) difference |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return difference === 0;
}
