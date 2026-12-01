import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/conversation_helpers.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';

/// The event kind literal for a missed call.
const String callEventKindMissed = 'missed';

/// The event kind for a call between devices whose call engines cannot talk.
const String callEventKindUpdateRequired = 'update_required';

/// How long a call lasted, in words: "2 min 5 s", or "45 s" under a minute.
/// Empty for a call that never connected.
String formatCallDuration(AppLocalizations l, BigInt durationMs) {
  final total =
      durationMs <= BigInt.zero ? 0 : (durationMs ~/ BigInt.from(1000)).toInt();
  if (total == 0) return '';
  final minutes = total ~/ 60, seconds = total % 60;
  return minutes == 0
      ? l.callLogSeconds(seconds)
      : l.callLogMinutesSeconds(minutes, seconds);
}

/// What a call entry in a DM's feed says: its title, when it rang and for
/// how long, and whether the call never connected. Read by `CallLogEntry`.
class CallLogSummary {
  const CallLogSummary(
    this.event, {
    required this.outgoing,
    required this.sentAtMs,
    required this.l,
  });

  final CallEvent event;

  /// Whether the user made the call.
  final bool outgoing;

  /// When it rang.
  final BigInt? sentAtMs;

  final AppLocalizations l;

  /// A missed call, or one between versions that cannot talk.
  bool get notConnected =>
      event.kind == callEventKindMissed ||
      event.kind == callEventKindUpdateRequired;

  String get title => switch (event.kind) {
        callEventKindMissed =>
          outgoing ? l.callLogNoAnswerLabel : l.callLogMissedLabel,
        callEventKindUpdateRequired => l.callLogUpdateRequiredLabel,
        _ => outgoing ? l.callLogOutgoingLabel : l.callLogIncomingLabel,
      };

  /// When it rang and, for a call that connected, how long it lasted.
  String get detail => [
        formatClock(sentAtMs, locale: l.localeName),
        formatCallDuration(l, event.durationMs),
      ].where((part) => part != null && part.isNotEmpty).join(', ');
}
