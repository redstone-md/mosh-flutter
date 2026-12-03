// What every route reads from a request: its JSON body and the device its
// secret proves.
import type { Context } from "hono";
import type { Device, DeviceStore } from "./store.ts";

/** 32 random bytes in unpadded base64url: device handles and secrets, and request secrets and handles. */
export const TOKEN = /^[A-Za-z0-9_-]{43}$/;

/** The device named in the path, if the request carries its secret. */
export async function owned(c: Context, store: DeviceStore): Promise<Device | undefined> {
  const secret = c.req.header("authorization")?.match(/^Bearer (\S+)$/)?.[1];
  const device = await store.get(c.req.param("handle") ?? "");
  if (!device || !secret) return undefined;
  return sameText(await sha256(secret), device.secretHash) ? device : undefined;
}

export async function json(c: Context): Promise<Record<string, unknown>> {
  const body: unknown = await c.req.json().catch(() => null);
  return typeof body === "object" && body !== null ? (body as Record<string, unknown>) : {};
}

export async function sha256(text: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** Compares two equal-length hex digests without an early exit. */
function sameText(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let difference = 0;
  for (let i = 0; i < a.length; i++) difference |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return difference === 0;
}
