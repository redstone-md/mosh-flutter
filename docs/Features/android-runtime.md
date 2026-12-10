# Android runtime ownership

`MoshApplication` lazily owns one Flutter engine for the process. The first
`MainActivity` starts Dart through Flutter's ordinary launch path, retaining
the requested entrypoint and arguments. A cold `MoshWaitingService` can instead
start that same engine after immediately posting its quiet foreground
notification. Creating the application alone does not start Dart or open history.
Both entries use the same installation DEK and native owners; cold execution
does not grant interactive access to chats.

Replacing an Activity reattaches that same engine and plugin registry. Its Dart
isolate, provider tree, native session owners and selected native call stay in
place. No old Activity framework snapshot is restored over the running tree.
The existing Rust shared node, encrypted store, DEK and native media owner remain
unchanged. Finishing the Activity releases its UI, not the process-owned engine.

Ringtone playback and call/PiP configuration belong to the engine. Ringtone uses
the application context. PiP attaches only its window and privacy shield to the
current Activity, restores the existing call's parameters and drops that Activity
reference on detach. Camera permission prompts remain Activity UI; disposing an
outstanding prompt refuses that request without destroying the call owner.
PiP reuses the native window shield and requires the current shield generation
after a video frame paints. A delayed acknowledgement for the same call from an
older Activity or PiP transition cannot uncover the new window.

The non-exported specialUse service implements execution eligibility for
[Android background waiting](../ADR/0048-android-background-waiting.md).
Setup and Stop waiting are durable installation choices. First run waits
only on a phone no push wakes (`MoshPush.reachesPhone`: no FCM in the build or
no Google Play services) and then asks once for the battery exemption; the
chat list's `DeliveryNotice` offers the remaining fix in one tap. Stop is committed
before acknowledgement; fresh native work facts release the service after
admitted calls/transfers finish. An intent revision rejects replies captured
before a later Stop or lifecycle transition.

Ordinary reclamation uses Android's sticky service restart. BOOT_COMPLETED uses
credential-encrypted preferences after first unlock and respects saved Stop.
An OS user-requested exit fences automatic restart until a real Activity reopen;
reopening never changes a separately saved Stop waiting choice. There is no
restart alarm or watchdog. OEM task removal may be reported as a user-requested
exit; it cannot safely be treated as permission to revive an application.
Once observed, this stop is durably latched; eviction from Android's bounded
exit history cannot clear it. Only a real Activity reopen clears the latch and
acknowledges the observed exit in one preference commit. Storage refusal keeps
automatic starts blocked.

One default-network observer forwards coalesced hints to the existing native
Moss owner on a bounded worker. Startup and handover use bounded partial wake
locks (15 and 10 seconds); continuous CPU wakefulness is not assumed. The quiet
service notification reflects actual native reachability and permission limits,
not merely the existence of a foreground service. Reachability is Moss's: a
ready waiting attachment in the background, a connected Moss peer on screen.
The notification follows it alone. Wake pushes are dropped, and the ones
shown before cleared when Mosh opens, only while Mosh's own delivery is
whole: Moss reachable and no Tor that a room needs still starting or failed
(`delivering` in the execution mirror). A Tor failure shows in the header
of the chats it holds up, not as "Connecting…" on the notification. Android can still reclaim
the process, and Doze/network/energy acceptance requires physical measurements.

A message is queued for notification whether Mosh is on screen or not, once
the installation saved its first execution intent. As in Telegram and Signal,
only the chat being read stays silent: the delivery pump asks
`chatOnScreenProvider`, which names a chat only while Mosh is interactive, the
app lock does not cover it and that chat is the open one, and acknowledges
such an entry without posting it. Every other chat, and every chat behind the
app lock or in the background, notifies under the privacy rules below.
Once a chat becomes the one being read, the same provider has the native
publisher cancel what was posted for it, its wake-push notification
included; each posted notification carries its conversation key for that.
Message requests are still left to the app while it is on screen. An open
iPhone follows the same rule through the unread toasts
(`unread_lifecycle_provider.dart`), and takes a chat's toast away when the
chat is opened; alerts the wake service delivered stay until tapped; a focused desktop window raises none and
shows its badges.

The native message publisher reuses the installed notification builder and
checks current app access, device lock and independent name/text consent
immediately before OS publication. A fresh install shows names and text;
hidden, locked content is generic, including public versions and OS metadata. Existing posted notifications are
reduced when native access or consent changes. An older durable revision cannot
overwrite a newer posted notification. Notification permission failure never
acknowledges a delivery record.

Explicit message-text consent uses the installed plugin's expanded BigText
template. Message bodies retain the native notification payload up to Android's
own rendering limits; the short sender-label limit does not truncate them.
Privacy reduction rebuilds both collapsed and expanded fields from the current
policy, including the generic public version.

## Call presentation and media

The same waiting adapter consumes durable native call revisions. AndroidX
CallStyle supplies incoming/ongoing notifications and its older-Android fallback.
Android accepts an ongoing CallStyle only from a foreground service, so while a
call lasts its notification replaces the waiting service's own (same id, no
tag), as Telegram's call service does; the waiting one returns when the call
ends. Without a running service the ongoing call posts a plain notification
with Hang up instead.
Generic lockscreen versions retain Answer/Decline while omitting caller identity.
Immutable explicit intents contain only a 256-bit one-use capability; session
and call identifiers remain in the native encrypted ledger. Intent identity uses
a hash so routine system intent diagnostics do not print that capability.
Call intent data is removed before Flutter route handling; ordinary invitation
deep links retain their existing behavior.

A bounded application queue retains actions until that same Dart owner attaches.
Full-screen presentation validates/selects a call without accepting it. Explicit
Answer follows the current native capability, visible permission and acceptance
path. Full-screen intent availability is checked on Android 14+; a denied grant
retains an actionable notification, and the background settings card offers
"Show calls on the lock screen", which explains why and then opens Android's
full-screen notification setting. No chat authentication grant is created.
An ephemeral native call-only flag covers even a chat grace period while a call
is shown over keyguard. Actual device unlock or final call completion removes
that window mode without changing the original chat deadline.

Before capture, the visible Activity and actual microphone/camera permissions
must allow typed foreground-service promotion. Promotion invalidates old work
facts, so a delayed zero-call reply cannot remove a newly admitted media type.
Idle waiting explicitly starts without microphone/camera types, including on
Android 10–13. Current native user-work facts drop media types after the call.
The existing ringtone player handles both Dart outgoing and native incoming
audio with separate identities, original expiry, silent/vibrate and DND limits.
No second player, engine, media owner or ringtone plugin is registered.

## User-started file transfers

Attachment offers create no download. Explicit user work uses a UIDT JobScheduler
job on Android 14+, or a separate correctly typed dataSync service earlier.
An actual late authenticated receiver request uses an ordinary constrained job;
an outstanding offer alone holds neither a job nor an active mesh. Scheduling
acceptance does not authorize bytes: actual OS start/stop callbacks update a
short native JNI grant, independently of Dart. Per-operation generations and a
process incarnation fence stale callbacks. The worker, DEK and checkpoints remain
with the existing native owner.

Both entries post generic progress before starting that same engine and respect
first unlock and OS user Stop. Native byte progress renews a two-minute execution
lease; a stalled transfer releases eligibility and retains its checkpoint. There
is no polling watchdog or automatic fresh UIDT from an invisible remote request.
Native completion, cancellation or removal releases the OS job/service. Transfer
completion never enables a saved Stop waiting choice.

On Android 8–13, explicit work saves at most 32 opaque operation IDs and their
direction in credential-encrypted preferences before acknowledging foreground
scheduling. OS sticky restart restores these hints after ordinary process
reclamation. After reboot, BOOT_COMPLETED restores them only after first unlock,
independently of Stop waiting. Android 14+ jobs already persist through the OS.
The encrypted native journal remains the authority for admission, checkpoints
and byte access; a hint cannot create a download or bypass a cancellation.
Fresh native terminal, absent or quiescent work retires its hint. Cancellation
also removes it durably. This is OS-owned recovery, with no timer, alarm or
second scheduler to revive a user-stopped application.
These paths follow Android's [sticky-service restart](https://developer.android.com/reference/android/app/Service#START_STICKY),
[first-unlock broadcasts](https://developer.android.com/privacy-and-security/direct-boot#get-notified-of-user-unlock)
and [Task Manager Stop behavior](https://developer.android.com/develop/background-work/services/fgs/handle-user-stopping).

Notifications expose only progress and an opaque operation ID. Cancel revokes
the native grant synchronously; its opaque action is saved before acknowledgement.
The same owner drains these actions before new deferred work, and acknowledges
their exact revisions only after native persistence. A delayed acknowledgement
cannot erase a newer action. Resume opens the ordinary protected Activity and
requires an eligible explicit user action. Notification content taps only open
the app; they do not restart a transfer. Actual Android constraints pause work
without claiming user cancellation.

## Verification

The Android instrumentation runner recreates the real Activity three times and
checks that the already executing engine is neither replaced nor restarted. It
uses the Android SDK's instrumentation API and adds no test dependency. Build
and run on a connected ARM64 device using the isolated application ID:

```sh
flutter build apk --debug --target-platform android-arm64
cd android
./gradlew connectedDebugAndroidTest -PmoshLinkedDmTest
```

This checks Activity/engine lifetime, not a live media session. Also run the
existing independent-installation DM/native-call integration scenarios and, on
a real phone, exchange messages and keep a bidirectional call running through
navigation and Activity recreation. Check audio routing, floating video and PiP.
Use a disposable test profile for a recreation during a call; do not enable
Android's global "Don't keep activities" option on a primary profile.

During implementation, production Kotlin/Java and the instrumentation runner
compiled against Android 36/Flutter 3.44.8; Flutter analysis, the existing
presentation/navigation/ringtone tests and the host JNI context probe passed.
No Android device was connected. Real Activity execution, call continuity and
physical-phone acceptance remain unverified.

The waiting intent/drain/privacy policies also run through
`node scripts/android-context-check.mjs`. Native app and notification
instrumentation sources compile. On an isolated, notification-enabled device,
pass `-e waitingNotifications true` to the instrumentation runner to exercise
actual OS extras, privacy reduction and stale revision replay. That check has
not been executed without a device.

The host probe also checks scheduling versus actual execution grants, stale stop
fencing, cold process incarnations and durable action acknowledgements. Transfer
Kotlin/Java and instrumentation compile against the SDK; no UIDT, dataSync,
constraint-loss or OS Stop behavior has been executed on a phone yet.
It also reconstructs opaque recovery state across owner replacement, checks
storage refusal and bounds, and reproduces an OS-stop history eviction before
verifying that the durable latch survives it. These host checks do not prove
that a particular device restarts a service or resumes a transfer after reboot.

## Wake pushes (FCM build)

A build with `--android-project-arg=moshFcm=true` is woken through Firebase
Cloud Messaging when background waiting is off or was killed
([ADR 0055](../ADR/0055-android-wakes-through-fcm.md)). It needs the Firebase
project's `google-services.json` in `android/app`, or at the path
`-PmoshFcmConfig` names. Its JVM tests run against a placeholder project:

```sh
cd android
./gradlew :app:testDebugUnitTest -PmoshFcm=true -PmoshFcmConfig=src/fcmTest/google-services.json
```

On a phone with Mosh swiped away and waiting off, a message from a contact
shows the chat's name and text under the lock screen settings, and a call
rings once its offer arrives.
