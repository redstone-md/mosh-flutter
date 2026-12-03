// What a wake is, independent of which push service carries it. Nothing
// here names a sender, a recipient or a chat: a message wake may carry the
// texts sealed for the phone's own keys, a call wake carries only the
// caller's random call id, and a request wake (a message request to a
// contact address) carries nothing at all.
import type { AppleDevice, Device, FcmDevice } from "./store.ts";

/** A wake for one device. `preview`: the texts sealed for the phone, opaque here (base64url). */
export type DeviceWake = { kind: "message"; preview?: string } | { kind: "call"; call: string };

/** A wake for the Android phones under a contact address's request handle; FCM only. */
export type RequestWake = { kind: "request" };

export type Wake = DeviceWake | RequestWake;

/** `gone`: the push service says the token no longer reaches an app. */
export type PushResult = "sent" | "gone" | "failed";

export interface Pusher<D extends Device = Device, W extends Wake = Wake> {
  send(device: D, token: string, wake: W): Promise<PushResult>;
}

/** The push services this host can reach; a host may have either or both. */
export interface Pushers {
  apple?: Pusher<AppleDevice, DeviceWake>;
  fcm?: Pusher<FcmDevice>;
}

/** Sends `wake` through the device's own push service. */
export function sendWake(pushers: Pushers, device: Device, token: string, wake: DeviceWake): Promise<PushResult> {
  switch (device.platform) {
    case "apple":
      return pushers.apple?.send(device, token, wake) ?? Promise.resolve("failed");
    case "fcm":
      return pushers.fcm?.send(device, token, wake) ?? Promise.resolve("failed");
  }
}

/** The token a wake goes to, or none when the phone gave none for it. */
export function tokenFor(device: Device, wake: DeviceWake): string | null {
  if (device.platform === "fcm") return device.fcm;
  return wake.kind === "call" ? device.voip : device.apns;
}
