import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:intl/intl.dart' show DateFormat;

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/shared/media_viewer.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/conversation/attachments.dart';
import 'package:mosh/src/state/conversation_providers.dart';

/// Opens the media viewer on an attachment of the conversation [target]: its
/// bar says who sent the file and when, and Save finds the file where it is
/// at the press, so a video opened while it streamed can be saved once it
/// has arrived. Two messages may carry one attachment, so [own] picks the
/// one that was pressed.
void showConversationMedia(
  BuildContext context,
  WidgetRef ref,
  AnyConversationTarget target,
  AttachmentDescriptor descriptor,
  String src, {
  bool? own,
}) {
  final l = AppLocalizations.of(context)!;
  final id = descriptor.attachmentId;
  final snapshot = conversationSnapshotProvider(target);
  final message = ref
      .read(snapshot)
      .value
      ?.messages
      .where((m) =>
          m.attachment?.attachmentId == id && (own == null || m.own == own))
      .firstOrNull;
  final sent = message == null
      ? null
      : [
          message.own ? l.chatListYou : message.fromDevice,
          if (message.sentAtMs case final at?) _sentAt(context, l, at),
        ].nonNulls.join(', ');
  // The container outlives the screen the viewer was opened from.
  final container = ProviderScope.containerOf(context, listen: false);
  showMediaViewer(
    context: context,
    descriptor: descriptor,
    src: src,
    sent: sent,
    localPath: () => container
        .read(snapshot)
        .value
        ?.attachments
        .where((a) => a.attachmentId == id)
        .firstOrNull
        ?.localPath,
  );
}

/// When a file was sent, as the viewer's bar says it: "Nov 21 at 9:38 AM",
/// with the year for a file of another year and the device's 24-hour
/// clock where it is set.
String _sentAt(BuildContext context, AppLocalizations l, BigInt sentAtMs) {
  final at = DateTime.fromMillisecondsSinceEpoch(sentAtMs.toInt());
  final date = at.year == DateTime.now().year
      ? DateFormat.MMMd(l.localeName)
      : DateFormat.yMMMd(l.localeName);
  final time = MaterialLocalizations.of(context).formatTimeOfDay(
      TimeOfDay.fromDateTime(at),
      alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context));
  return l.mediaViewerSentAt(date.format(at), time);
}
