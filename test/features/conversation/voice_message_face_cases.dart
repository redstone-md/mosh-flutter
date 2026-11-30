// How a voice message's card reads at each moment of its transfer and its
// playback: the round button and the line under the wave.
import 'package:flutter/widgets.dart' show Locale;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/conversation/conversation_attachment.dart';
import 'package:mosh/src/features/conversation/voice_message_face.dart';
import 'package:mosh/src/rust/attachment_runtime.dart' show VoiceMeta;
import 'package:mosh/src/rust/conversation/attachments.dart';

final _l = lookupAppLocalizations(const Locale('en'));

/// A 4.2 s voice message, incoming unless [own], in [state] when a
/// transfer view exists.
ConversationAttachment _voice(
        {AttachmentState? state, String? path, bool own = false}) =>
    ConversationAttachment(
      descriptor: AttachmentDescriptor(
        attachmentId: 'voice',
        contentHash: 'hash',
        fileName: 'voice.m4a',
        mime: 'audio/mp4',
        totalSize: BigInt.from(1024),
        voice: const VoiceMeta(durationMs: 4200, peaksB64: ''),
      ),
      view: state == null
          ? null
          : AttachmentView(
              attachmentId: 'voice',
              direction: 'incoming',
              state: state,
              completedChunks: BigInt.from(5),
              chunkCount: BigInt.from(10),
              localPath: path,
            ),
      own: own,
    );

VoiceMessageFace _face(ConversationAttachment attachment,
        {bool playing = false,
        Duration position = Duration.zero,
        bool busy = false,
        bool hasPlayer = true}) =>
    voiceMessageFace(attachment, _l,
        playing: playing, position: position, busy: busy, hasPlayer: hasPlayer);

void main() {
  group('voiceMessageFace', () {
    test('a message on offer', () {
      expect(_face(_voice(state: AttachmentState.offered)), (
        glyph: MoshIcons.play,
        label: 'Play voice message',
        loading: false,
        enabled: true,
        failed: false,
        detail: '0:04',
      ));
    });

    test('a message on offer while another transfer runs', () {
      expect(_face(_voice(state: AttachmentState.offered), busy: true).enabled,
          isFalse);
    });

    test('an own message with no file here', () {
      expect(_face(_voice(own: true)).enabled, isFalse);
    });

    test('a message still arriving', () {
      expect(_face(_voice(state: AttachmentState.downloading)), (
        glyph: MoshIcons.play,
        label: 'Play voice message',
        loading: true,
        enabled: false,
        failed: false,
        detail: 'Loading',
      ));
    });

    for (final state in [AttachmentState.failed, AttachmentState.cancelled]) {
      test('a ${state.name} transfer', () {
        expect(_face(_voice(state: state)), (
          glyph: MoshIcons.refresh,
          label: 'Retry',
          loading: false,
          enabled: true,
          failed: true,
          detail: 'Could not load',
        ));
      });
    }

    test('a message that is here', () {
      final here = _voice(state: AttachmentState.available, path: '/d/v.m4a');
      expect(_face(here, busy: true).enabled, isTrue);
    });

    test('a message that is here with no player', () {
      final here = _voice(state: AttachmentState.available, path: '/d/v.m4a');
      expect(_face(here, hasPlayer: false).enabled, isFalse);
    });

    test('a message playing from its start', () {
      final face = _face(_voice(), playing: true);
      expect((face.glyph, face.label, face.detail),
          (MoshIcons.pause, 'Pause voice message', '0:00 / 0:04'));
    });

    test('a message paused part way', () {
      final face =
          _face(_voice(), position: const Duration(milliseconds: 1500));
      expect((face.glyph, face.detail), (MoshIcons.play, '0:01 / 0:04'));
    });
  });
}
