import 'dart:ui' show FontFeature;

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/shared/mosh_notice.dart' show MoshNoticeTone;
import 'package:mosh/src/rust/private_dm_runtime/transport/call_path.dart';
import 'call_clock.dart';
import 'call_notice.dart';
import 'call_view_state.dart';
import 'call_who_line.dart';

/// The operator every relay Mosh runs declares (`onion_relay.operator` in
/// its Moss config, mosh-wake/README.md).
const moshOperator = 'mosh';

/// What a screen reader calls a call in [phase]. An answer waiting for
/// confirmation is still the incoming call; its status says what it waits for.
String callLabel(CallViewPhase phase, AppLocalizations l) => switch (phase) {
      CallViewPhase.incoming ||
      CallViewPhase.confirming =>
        l.callIncomingAriaLabel,
      CallViewPhase.outgoing => l.callOutgoingAriaLabel,
      CallViewPhase.active => l.callActiveAriaLabel,
    };

/// How [call] is going at [now], in milliseconds since the epoch. A
/// minimized call names a [muted] microphone after the time, before what
/// is still under way, so the line ends with that ellipsis.
String callStatus(CallViewState call, AppLocalizations l, int now,
    {bool muted = false}) {
  if (call.audioFailed) return l.callAudioFailed;
  if (call.phase == CallViewPhase.confirming) return l.callAnswerPending;
  if (call.phase != CallViewPhase.active) {
    return call.phase == CallViewPhase.incoming
        ? l.callIncomingStatus
        : l.callOutgoingStatus;
  }
  final clock = formatCallClock(BigInt.from(now - call.startedAtMs));
  final time = muted ? l.callMuted(clock) : clock;
  if (call.media?.reconnecting == true) return l.callReconnecting(time);
  return call.audioReady ? time : l.callAudioConnecting(time);
}

/// The warning [call] goes on with, or the error that stopped a part of it.
CallNotice? callNotice(CallViewState call, AppLocalizations l) {
  if (call.error case final error?) return CallNotice.error(error);
  if (call.occupancyConflict) {
    return CallNotice.warning(l.callOccupancyConflict);
  }
  if (call.media?.cameraFailed == true) {
    return CallNotice.warning(l.callCameraUnavailable);
  }
  if (call.phase == CallViewPhase.active &&
      call.media?.microphoneAvailable == false) {
    return CallNotice.warning(l.callMicrophoneUnavailable);
  }
  if (call.phase == CallViewPhase.active &&
      call.media?.route.kind == CallRouteKind.failed) {
    return CallNotice.warning(l.callPathFailed);
  }
  return null;
}

/// Which way the media of an answered [call] goes, from the route that
/// carried its last packet; null until one did. An onion relay is Mosh's
/// when it declares Mosh as its operator and a network member otherwise:
/// the tag is self-declared, so no other name it chose is shown.
String? callPath(CallViewState call, AppLocalizations l) {
  final route = call.media?.route;
  if (call.phase != CallViewPhase.active || route == null) return null;
  return switch (route.kind) {
    CallRouteKind.onion when route.relays.isEmpty => l.callPathOnion,
    CallRouteKind.onion => l.callPathOnionVia(route.relays
        .map((r) => r.operatorName == moshOperator
            ? l.callRelayMosh
            : l.callRelayMember)
        .join(' · ')),
    CallRouteKind.direct => l.callPathDirect,
    CallRouteKind.relayed => l.callPathRelayed,
    CallRouteKind.connecting || CallRouteKind.failed => null,
  };
}

/// Whether [call] waits for its user to say if it may go direct.
bool asksToGoDirect(CallViewState call) =>
    call.phase == CallViewPhase.active && call.media?.route.askDirect == true;

/// What a minimized call says beside the name: a warning or an error in
/// place of how the call is going, since it has one line for both.
CallLine callLine(CallViewState call, AppLocalizations l, int now,
    List<FontFeature>? figures) {
  if (callNotice(call, l) case final notice?) {
    return CallLine(notice.text, tone: notice.tone);
  }
  // Failed audio is the status itself, in the tone the open call gives it.
  if (call.audioFailed) {
    return CallLine(callStatus(call, l, now), tone: MoshNoticeTone.error);
  }
  return CallLine(callStatus(call, l, now, muted: call.muted),
      fontFeatures: figures);
}
