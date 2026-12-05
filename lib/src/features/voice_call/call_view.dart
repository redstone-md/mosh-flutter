import 'dart:async';
import 'package:flutter/foundation.dart';

import 'package:flutter/material.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'call_controls.dart';
import 'call_plate.dart';
import 'call_status.dart';
import 'call_strip.dart';
import 'incoming_call_card.dart';
import 'call_window_parts.dart' show CallFullScreen;
import 'package:mosh/src/features/voice_call/call_view_state.dart';
import 'call_video_textures.dart';
import 'call_window.dart';
import 'call_devices_dialog.dart';
import 'call_direct_ask.dart';
import 'floating_call_view.dart';

/// Shared call presentation. It never creates an audio or signaling owner.
class CallView extends StatefulWidget {
  const CallView({
    super.key,
    required this.call,
    required this.onAction,
    this.form = CallForm.open,
    this.onOpen,
    this.onMinimize,
    this.now = _now,
    this.video,
    this.onDeviceSelected,
    this.fullScreen,
  });

  final CallViewState call;
  final void Function(CallViewAction) onAction;
  final CallForm form;

  /// Opens a minimized call over the window. Without it a press on the
  /// strip's name opens the conversation, as the strip under an app without
  /// the call engine does.
  final VoidCallback? onOpen;
  final VoidCallback? onMinimize;
  final int Function() now;
  final ValueListenable<CallVideoPictures>? video;
  final void Function(CallViewCommand)? onDeviceSelected;

  /// The desktop's full screen switch, shown by the open call.
  final CallFullScreen? fullScreen;
  static int _now() => DateTime.now().millisecondsSinceEpoch;

  @override
  State<CallView> createState() => _CallViewState();
}

class _CallViewState extends State<CallView> {
  Timer? _ticker;

  @override
  void initState() {
    super.initState();
    _ticker = Timer.periodic(const Duration(seconds: 1), (_) {
      if (widget.call.phase == CallViewPhase.active) setState(() {});
    });
  }

  @override
  void dispose() {
    _ticker?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final call = widget.call;
    final active = call.phase == CallViewPhase.active;
    final label = callLabel(call.phase, l);
    final figures = active ? const [FontFeature.tabularFigures()] : null;
    void openConversation() => widget.onAction(CallViewAction.openConversation);
    if (widget.form != CallForm.open) {
      return _minimized(l, label, figures, openConversation);
    }
    final window = CallWindow(
        label: label,
        peer: call.peer,
        status: callStatus(call, l, widget.now()),
        statusFontFeatures: figures,
        path: callPath(call, l),
        failed: call.audioFailed || call.error != null,
        muted: call.muted,
        notice: callNotice(call, l),
        video: widget.video,
        remoteCamera: active && call.media?.remoteCamera == true,
        onOpenConversation: openConversation,
        onMinimize: widget.onMinimize,
        fullScreen: widget.fullScreen,
        controls: CallControls(call, l, widget.onAction,
                devices: widget.onDeviceSelected == null
                    ? null
                    : () => unawaited(_devices()))
            .dock);
    if (!asksToGoDirect(call)) return window;
    return Stack(fit: StackFit.expand, children: [
      window,
      CallDirectAsk(
          onDirect: () => widget.onAction(CallViewAction.callDirectly),
          onEnd: () => widget.onAction(CallViewAction.end)),
    ]);
  }

  /// The call beside the chats, in the shape of [CallView.form].
  Widget _minimized(AppLocalizations l, String label,
      List<FontFeature>? figures, VoidCallback openConversation) {
    final call = widget.call;
    final controls = CallControls(call, l, widget.onAction);
    final video = widget.video;
    if (widget.form == CallForm.tile && video != null) {
      return FloatingCallView(
          peer: call.peer,
          remoteCamera: call.media?.remoteCamera == true,
          video: video,
          onOpen: widget.onOpen,
          end: controls.end);
    }
    if (widget.form == CallForm.card) {
      return IncomingCallCard(
          label: label,
          peer: call.peer,
          status: callStatus(call, l, widget.now()),
          decline: controls.end,
          accept: controls.accept,
          onOpen: widget.onOpen);
    }
    final line = callLine(call, l, widget.now(), figures);
    return widget.form == CallForm.plate
        ? CallPlate(
            label: label,
            peer: call.peer,
            line: line,
            controls: controls.minimized,
            onOpen: widget.onOpen)
        : CallStrip(
            label: label,
            peer: call.peer,
            line: line,
            controls: controls.minimized,
            onOpen: widget.onOpen ?? openConversation,
            openTooltip: widget.onOpen == null ? null : l.callExpand);
  }

  Future<void> _devices() async {
    final shown = widget.call;
    final command = await showCallDevices(context, shown);
    if (mounted &&
        command != null &&
        command.matchesCall(widget.call.sessionId, widget.call.callId)) {
      widget.onDeviceSelected?.call(command);
    }
  }
}
