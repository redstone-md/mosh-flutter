# ADR 0048: Android background waiting over Moss

Date: 2026-10-25.
Status: Accepted; implemented on `feat/android-background`, physical acceptance pending.

Android needs incoming calls and message notifications without FCM or Google
Play services, while retaining a full active mesh in idle conflicts with the
energy goal. Native checks confirmed that the existing relay carrier forwards
encrypted traffic to a connected leaf; the baseline C API had no economical
waiting mode. See the [feasibility evidence](../Proposals/issue-94-moss-wake.research.md).

Mosh opts into an economical waiting mode in Moss and reuses its relay carrier.
The integration is opt-in for applications using Moss, not for the Mosh user:
Mosh selects waiting automatically when appropriate after initial setup.
Existing defaults for desktop, gaming and SSH consumers remain unchanged.
This keeps transport ownership in Moss and avoids selecting a separate push
provider or hosted broker before one is shown necessary. A reduced startup
configuration alone has not established the required lifecycle or energy use.

Waiting is owned inside the Mosh APK with a persistent quiet notification and
a Stop waiting action. Target background reception after minimizing, screen
locking, task removal and ordinary process reclamation, beginning after the
first Android unlock following reboot. Explicit user stopping requires manual
opening rather than a restart loop. These remain physical-device acceptance
targets, not guarantees established by the relay tests.
Waiting starts after initial setup; the app's Stop waiting action persists an
off preference until explicit re-enabling and must not end an ongoing call.
A refused battery exemption results in limited background availability, without
repeated permission prompts or a claim of guaranteed reachability.
Waiting must not start automatic media or clear-preview downloads. Transfers
already initiated by the user continue, including after Stop waiting; the
saved waiting preference stays off when that work finishes.

On 2026-10-26, the owner expanded the completion boundary to include recovery
of missed messages in private DMs, private groups and public channels. Live
background notifications alone do not complete this slice. Recovery uses
available authorized holders and waits when none is reachable; there is no
central message archive. Private-group recovery respects membership intervals,
including joining, removal and rejoining. Ordinary offline periods retain
access; public channels expose available retained history.

On 2026-10-26, the owner rejected manual administrator approval of recovered
history. Recovery must discover authorized copies, verify retained evidence and
import automatically without an approval queue or per-batch action. Preserve
original authorship, membership boundaries and separate organization-group
authority. The owner accepted recovery from a currently authorized holder,
explicitly trusting that holder's historical-context assertion. Original author
signatures remain distinct; a dishonest holder can lie or collude with a departed
author. Its receipt does not independently prove pre-removal creation time.
The owner approved the precise automatic evidence and legacy compatibility
contract after clarification; the earlier administrator proposal is withdrawn.

On 2026-12-10, the owner adopted Telegram's background defaults: a push
service is the main channel where the phone has one (ADR 0055), and waiting
is the main channel only where it has none. First run turns waiting on only
without FCM, asks for notifications and, when it waits, once for the battery
exemption. The chat list names the one cause that may delay messages, with
the action that removes it: notifications off, no background channel at all,
the system stopping the service, or battery optimization while waiting.

Mosh app lock protects chat access independently of background reception.
The user may hide names and text in notifications while app lock is active,
including on Android's lock screen; a fresh install shows them, as other
messengers do (owner decision of 2026-12-10). Android's own disclosure settings still take precedence, and
showing a notification preview does not unlock the chat interface.
The configurable UI re-lock delay also applies when Android locks its screen;
its settings do not change the background key-access policy.

The restriction is on Google-hosted event delivery through FCM. Google STUN
remains permitted for address discovery; it does not receive Mosh chat messages
or call offers. This is not a blanket prohibition on network contact with Google.
On 2026-11-19 the owner lifted the restriction for the Google Play and GitHub
builds, which are also woken through FCM when waiting is stopped or killed
([ADR 0055](0055-android-wakes-through-fcm.md)); the F-Droid build keeps it.

This direction extends the foreground-only Android scope of
[ADR 0034](0034-android-linked-text-dm.md), retaining the native media ownership
of [ADR 0044](0044-native-call-media-over-moss.md). Key access before app unlock is
defined by [ADR 0049](0049-android-background-key-access.md). This adds no shipped
background guarantees. The [implementation plan](../Proposals/android-background-implementation.plan.md)
records the approved contracts, integrated execution/key/transport boundaries,
software verification and remaining phone energy/reliability checks.

Selecting this direction does not authorize edits to the Moss submodule or
changes to its public API. Those require a concrete reviewed proposal and
coordination with its maintainer before implementation.
The owner subsequently approved the [Moss contract](../Proposals/android-moss-waiting-contract.plan.md)
and a separate upstream PR without an upstream merge.
