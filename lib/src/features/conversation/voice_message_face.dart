import 'package:flutter/widgets.dart' show IconData;
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/shared/voice_composer.dart'
    show formatVoiceClock;
import 'package:mosh/src/rust/conversation/attachments.dart'
    show AttachmentState;

import 'conversation_attachment.dart';

/// How a voice message's card reads at one moment: the round button's
/// [glyph] and [label], whether it spins ([loading]) or acts ([enabled]),
/// and the [detail] line under the wave, in the error's ink when [failed].
typedef VoiceMessageFace = ({
  IconData glyph,
  String label,
  bool loading,
  bool enabled,
  bool failed,
  String detail,
});

/// The face of the voice message [attachment] while its player is
/// [playing] at [position]. [busy] is another transfer running, and
/// [hasPlayer] whether the card could make a player.
VoiceMessageFace voiceMessageFace(
  ConversationAttachment attachment,
  AppLocalizations l, {
  required bool playing,
  required Duration position,
  required bool busy,
  required bool hasPlayer,
}) {
  // A transfer that failed or was stopped has no audio to play: the
  // button tries again.
  final failed =
      attachment.failed || attachment.state == AttachmentState.cancelled;
  // The audio is still arriving: the button spins.
  final loading = attachment.progress != null;
  final (glyph, label) = failed
      ? (MoshIcons.refresh, l.attachmentRetry)
      : playing
          ? (MoshIcons.pause, l.voiceMessagePauseLabel)
          : (MoshIcons.play, l.voiceMessagePlayLabel);
  return (
    glyph: glyph,
    label: label,
    loading: loading,
    // A note that is here needs a player; one that is not, a free
    // transfer to fetch it.
    enabled: !loading &&
        (attachment.localPath != null
            ? hasPlayer
            : !(busy || attachment.outgoing)),
    failed: failed,
    detail: _detail(attachment, l,
        failed: failed, loading: loading, playing: playing, position: position),
  );
}

/// How long the message is, how far it has played, or why it cannot.
String _detail(
  ConversationAttachment attachment,
  AppLocalizations l, {
  required bool failed,
  required bool loading,
  required bool playing,
  required Duration position,
}) {
  if (failed) return l.attachmentMediaFailed;
  if (loading) return l.voiceMessageLoading;
  final length = formatVoiceClock(attachment.descriptor.voice?.durationMs ?? 0);
  return playing || position.inMilliseconds > 0
      ? '${formatVoiceClock(position.inMilliseconds)} / $length'
      : length;
}
