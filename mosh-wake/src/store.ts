// What the service keeps: which push tokens a wake handle reaches, which
// contact address's request handle each device joined, and the request
// handles a reset retired, each with the handle it was rotated into.
// Async, so a worker port can put it in D1 or KV unchanged.

declare const handleKind: unique symbol;
/** A device's own wake handle: whoever holds it may wake that one phone. */
export type DeviceHandle = string & { readonly [handleKind]: "device" };
/** A contact address's request handle (requests.ts): it wakes every phone that joined it. */
export type RequestHandle = string & { readonly [handleKind]: "request" };

/** APNs has a separate sandbox for development builds. */
export type Environment = "sandbox" | "production";

/** An iPhone: alert and PushKit tokens, hex. */
export interface AppleTokens {
  platform: "apple";
  /** Token for visible notifications. */
  apns: string | null;
  /** PushKit token for calls. */
  voip: string | null;
  environment: Environment;
}

/** An Android phone with Google Play services: its Firebase installation id, for both kinds. */
export interface FcmTokens {
  platform: "fcm";
  fcm: string | null;
}

export type Tokens = AppleTokens | FcmTokens;
export type Platform = Tokens["platform"];

export type Device = {
  /** Shared with contacts; anyone holding it may ask for a push. */
  handle: DeviceHandle;
  /** SHA-256 of the secret only the phone holds, for updates and removal. */
  secretHash: string;
} & Tokens;

export type AppleDevice = Extract<Device, { platform: "apple" }>;
export type FcmDevice = Extract<Device, { platform: "fcm" }>;

export interface DeviceStore {
  get(handle: DeviceHandle): Promise<Device | undefined>;
  put(device: Device): Promise<void>;
  delete(handle: DeviceHandle): Promise<void>;
  /** Drops `token` from the device if it still has it (the push service said it is dead). */
  forgetToken(handle: DeviceHandle, token: string): Promise<void>;
  /**
   * Puts the device under the request handle `request` (ADR 0056), one at a
   * time; false, changing nothing, when a reset retired `request`. The check
   * and the write are one step, so a rotation lands before or after it.
   */
  joinRequest(handle: DeviceHandle, request: RequestHandle): Promise<boolean>;
  /** The devices under the request handle `request`, at most `limit`. */
  requestMembers(request: RequestHandle, limit: number): Promise<Device[]>;
  /**
   * Moves the devices under `from` to `to`, retires `from` into `to` so none
   * joins it again, and revives `to` if it was retired into `from`. A retired
   * `from` makes it a repeat that changes nothing; false, changing nothing,
   * when `to` was retired into another handle. One step, as joinRequest.
   */
  rotateRequest(from: RequestHandle, to: RequestHandle): Promise<boolean>;
  /** The handle a retired `request` was rotated into; undefined while it is live. */
  retiredInto(request: RequestHandle): Promise<RequestHandle | undefined>;
}
