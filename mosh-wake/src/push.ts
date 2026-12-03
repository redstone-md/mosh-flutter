// What a wake is, independent of which push service carries it. Nothing
// here names a sender, a recipient or a chat: a message wake may carry the
// texts sealed for the phone's own keys, a call wake carries only the
// caller's random call id, and a request wake (a message request to a
// contact address) carries nothing at all.
import type { AppleDevice, Device, FcmDevice } from "./store.ts";

/** `preview`: the texts sealed for the phone, opaque here (base64url). */
export type Wake = { kind: "message"; preview?: string } | { kind: "call"; call: string } | { kind: "request" };

/** What a device's own wake handle is woken for; an iPhone takes only these, as iOS has no request wakes. */
export type DeviceWake = Exclude<Wake, { kind: "request" }>;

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

/** One push: a device, its token for the wake, and the wake, by the push service that carries it. */
export type Push =
  | { platform: "apple"; device: AppleDevice; token: string; wake: DeviceWake }
  | { platform: "fcm"; device: FcmDevice; token: string; wake: Wake };

/**
 * The push `wake` takes to `device`, or none when the phone gave no token
 * for it. An iPhone is never woken for a request: iOS has no request wakes.
 */
export function pushFor(device: Device, wake: Wake): Push | null {
  if (device.platform === "fcm") return device.fcm ? { platform: "fcm", device, token: device.fcm, wake } : null;
  if (wake.kind === "request") return null;
  const token = wake.kind === "call" ? device.voip : device.apns;
  return token ? { platform: "apple", device, token, wake } : null;
}

/** Sends `push` through the device's own push service. */
export function sendWake(pushers: Pushers, push: Push): Promise<PushResult> {
  const sent =
    push.platform === "apple"
      ? pushers.apple?.send(push.device, push.token, push.wake)
      : pushers.fcm?.send(push.device, push.token, push.wake);
  return sent ?? Promise.resolve("failed");
}
