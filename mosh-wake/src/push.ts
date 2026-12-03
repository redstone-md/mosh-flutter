// What a wake is, independent of which push service carries it. Nothing
// here names a sender, a recipient or a chat: a message wake may carry the
// texts sealed for the phone's own keys, a call wake carries only the
// caller's random call id, and a request wake (a message request to a
// contact address) carries nothing at all.
import type { AppleDevice, Device, FcmDevice } from "./store.ts";

/** `preview`: the texts sealed for the phone, opaque here (base64url). */
export type Wake = { kind: "message"; preview?: string } | { kind: "call"; call: string } | { kind: "request" };

/** What an iPhone is woken for: iOS has no request wakes. */
export type AppleWake = Exclude<Wake, { kind: "request" }>;

/** `gone`: the push service says the token no longer reaches an app. */
export type PushResult = "sent" | "gone" | "failed";

export interface Pusher<D extends Device = Device, W extends Wake = Wake> {
  send(device: D, token: string, wake: W): Promise<PushResult>;
}

/** The push services this host can reach; a host may have either or both. */
export interface Pushers {
  apple?: Pusher<AppleDevice, AppleWake>;
  fcm?: Pusher<FcmDevice>;
}

/** Sends `wake` through the device's own push service. */
export function sendWake(pushers: Pushers, device: Device, token: string, wake: Wake): Promise<PushResult> {
  switch (device.platform) {
    case "apple":
      if (wake.kind === "request") return Promise.resolve("failed");
      return pushers.apple?.send(device, token, wake) ?? Promise.resolve("failed");
    case "fcm":
      return pushers.fcm?.send(device, token, wake) ?? Promise.resolve("failed");
  }
}

/** The token a wake goes to, or none when the phone gave none for it. */
export function tokenFor(device: Device, wake: Wake): string | null {
  if (device.platform === "fcm") return device.fcm;
  switch (wake.kind) {
    case "call":
      return device.voip;
    case "message":
      return device.apns;
    case "request":
      return null;
  }
}
