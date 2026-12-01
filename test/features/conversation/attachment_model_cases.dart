// How one attachment reads for its card: direction, state, paths, transfer
// control, progress and what opening it does.
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/conversation_attachment.dart';
import 'package:mosh/src/features/conversation/conversation_state.dart';
import 'package:mosh/src/features/shared/attachment_open.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/conversation/attachments.dart';

const _target = DmTarget('peer');

AttachmentDescriptor _descriptor(String mime, {String? thumbnail}) =>
    AttachmentDescriptor(
      attachmentId: 'a1',
      contentHash: 'h-a1',
      fileName: 'file',
      mime: mime,
      totalSize: BigInt.from(1024),
      thumbnailB64: thumbnail,
    );

AttachmentView _view(
  AttachmentState state, {
  String direction = 'incoming',
  int completed = 0,
  int chunks = 0,
  String? localPath,
  String? previewPath,
}) =>
    AttachmentView(
      attachmentId: 'a1',
      direction: direction,
      state: state,
      completedChunks: BigInt.from(completed),
      chunkCount: BigInt.from(chunks),
      localPath: localPath,
      previewPath: previewPath,
    );

ConversationAttachment _attachment({
  String mime = 'application/pdf',
  AttachmentView? view,
  bool own = false,
  String? thumbnail,
}) =>
    ConversationAttachment(
      descriptor: _descriptor(mime, thumbnail: thumbnail),
      view: view,
      own: own,
    );

/// An open plan as plain values, so a test compares it whole.
(String, bool, bool) _plan(ConversationAttachment attachment) {
  final plan = attachment.openPlan(_target);
  final intent = switch (plan.intent) {
    AttachmentNoopOpenIntent() => 'nothing',
    AttachmentMediaOpenIntent(:final src) => 'viewer $src',
    AttachmentExternalOpenIntent(:final localPath) => 'system app $localPath',
  };
  return (intent, plan.download, plan.wait);
}

String _pending(ConversationAttachment attachment) =>
    switch (attachment.resolvePendingOpen()) {
      ConversationPendingShow(:final src) => 'show $src',
      ConversationPendingDropped() => 'dropped',
      ConversationPendingNone() => 'none',
    };

void main() {
  group('ConversationAttachment', () {
    group('outgoing', () {
      test('an own message without a transfer', () {
        expect(_attachment(own: true).outgoing, isTrue);
      });

      test("someone else's message without a transfer", () {
        expect(_attachment().outgoing, isFalse);
      });

      test('an outgoing transfer on an incoming message', () {
        final attachment = _attachment(
            view: _view(AttachmentState.offered, direction: 'outgoing'));
        expect(attachment.outgoing, isTrue);
      });

      test('an incoming transfer on an own message', () {
        final attachment =
            _attachment(own: true, view: _view(AttachmentState.offered));
        expect(attachment.outgoing, isFalse);
      });
    });

    group('state', () {
      test('an own file without a transfer is here', () {
        expect(_attachment(own: true).state, AttachmentState.available);
      });

      test('an incoming file without a transfer is on offer', () {
        expect(_attachment().state, AttachmentState.offered);
      });

      test('a transfer says where it is', () {
        final attachment =
            _attachment(own: true, view: _view(AttachmentState.paused));
        expect(attachment.state, AttachmentState.paused);
      });
    });

    group('localPath', () {
      test('a file that is here', () {
        final attachment = _attachment(
            view: _view(AttachmentState.available, localPath: '/d/file'));
        expect(attachment.localPath, '/d/file');
      });

      test('an empty path', () {
        final attachment =
            _attachment(view: _view(AttachmentState.available, localPath: ''));
        expect(attachment.localPath, isNull);
      });

      test('a failed transfer keeps a stale path hidden', () {
        final attachment = _attachment(
            view: _view(AttachmentState.failed, localPath: '/d/file'));
        expect(attachment.localPath, isNull);
      });
    });

    group('localImagePreview', () {
      test('a picture that is here shows itself', () {
        final attachment = _attachment(
            mime: 'image/png',
            view: _view(AttachmentState.available,
                localPath: '/d/pic.png', previewPath: '/d/preview.jpg'));
        expect(attachment.localImagePreview, '/d/pic.png');
      });

      test('a picture on its way shows its preview', () {
        final attachment = _attachment(
            mime: 'image/png',
            view:
                _view(AttachmentState.offered, previewPath: '/d/preview.jpg'));
        expect(attachment.localImagePreview, '/d/preview.jpg');
      });

      test('a video that is here shows its preview, not the video', () {
        final attachment = _attachment(
            mime: 'video/mp4',
            view: _view(AttachmentState.available,
                localPath: '/d/clip.mp4', previewPath: '/d/preview.jpg'));
        expect(attachment.localImagePreview, '/d/preview.jpg');
      });
    });

    group('clearPreviewPath', () {
      test('a video preview', () {
        final attachment = _attachment(
            mime: 'video/mp4',
            view:
                _view(AttachmentState.offered, previewPath: '/d/preview.jpg'));
        expect(attachment.clearPreviewPath, '/d/preview.jpg');
      });

      test('an empty preview path', () {
        final attachment = _attachment(
            mime: 'image/png',
            view: _view(AttachmentState.offered, previewPath: ''));
        expect(attachment.clearPreviewPath, isNull);
      });

      test('a document never shows a preview', () {
        final attachment = _attachment(
            view:
                _view(AttachmentState.offered, previewPath: '/d/preview.jpg'));
        expect(attachment.clearPreviewPath, isNull);
      });
    });

    group('hasMediaPreview', () {
      test('a picture with a local preview', () {
        final attachment = _attachment(
            mime: 'image/png',
            view:
                _view(AttachmentState.offered, previewPath: '/d/preview.jpg'));
        expect(attachment.hasMediaPreview, isTrue);
      });

      test('a video with a thumbnail', () {
        expect(
            _attachment(mime: 'video/mp4', thumbnail: 'AAAA').hasMediaPreview,
            isTrue);
      });

      test('an empty thumbnail', () {
        expect(_attachment(mime: 'image/png', thumbnail: '').hasMediaPreview,
            isFalse);
      });

      test('a document with a thumbnail', () {
        expect(_attachment(thumbnail: 'AAAA').hasMediaPreview, isFalse);
      });

      test('an audio file with no thumbnail', () {
        expect(_attachment(mime: 'audio/mpeg').hasMediaPreview, isFalse);
      });
    });

    group('transferControl', () {
      for (final (state, action) in [
        (AttachmentState.offered, AttachmentTransferAction.download),
        (AttachmentState.paused, AttachmentTransferAction.resumeDownload),
        (AttachmentState.cancelled, AttachmentTransferAction.retryDownload),
        (AttachmentState.failed, AttachmentTransferAction.retry),
        (AttachmentState.downloading, AttachmentTransferAction.cancel),
      ]) {
        test('an incoming ${state.name} file', () {
          expect(_attachment(view: _view(state)).transferControl(busy: false),
              (action: action, enabled: true));
        });
      }

      test('an incoming file that is here', () {
        final attachment = _attachment(
            view: _view(AttachmentState.available, localPath: '/d/file'));
        expect(attachment.transferControl(busy: false), isNull);
      });

      test('an outgoing file', () {
        final attachment = _attachment(
            view: _view(AttachmentState.failed, direction: 'outgoing'));
        expect(attachment.transferControl(busy: false), isNull);
      });

      test('a download while another transfer runs', () {
        expect(_attachment().transferControl(busy: true),
            (action: AttachmentTransferAction.download, enabled: false));
      });

      test('a running download while another transfer runs', () {
        final attachment =
            _attachment(view: _view(AttachmentState.downloading));
        expect(attachment.transferControl(busy: true),
            (action: AttachmentTransferAction.cancel, enabled: true));
      });
    });

    group('progress', () {
      test('a file that is not downloading', () {
        expect(_attachment().progress, isNull);
      });

      test('a download of unknown size', () {
        final attachment =
            _attachment(view: _view(AttachmentState.downloading));
        expect(attachment.progress, (fraction: null, percent: 0));
      });

      test('a download one chunk of three in', () {
        final attachment = _attachment(
            view: _view(AttachmentState.downloading, completed: 1, chunks: 3));
        expect(attachment.progress, (fraction: 1 / 3, percent: 33));
      });

      test('more chunks reported than the file has', () {
        final attachment = _attachment(
            view: _view(AttachmentState.downloading, completed: 5, chunks: 4));
        expect(attachment.progress, (fraction: 1.0, percent: 100));
      });

      test('a negative chunk count done', () {
        final attachment = _attachment(
            view: _view(AttachmentState.downloading, completed: -1, chunks: 4));
        expect(attachment.progress, (fraction: 0.0, percent: 0));
      });
    });

    group('openPlan', () {
      test('a picture that is here opens in the viewer', () {
        final attachment = _attachment(
            mime: 'image/png',
            view: _view(AttachmentState.available, localPath: '/d/pic.png'));
        expect(_plan(attachment), ('viewer file:///d/pic.png', false, false));
      });

      test('a document that is here opens in the system app', () {
        final attachment = _attachment(
            view: _view(AttachmentState.available, localPath: '/d/file.pdf'));
        expect(_plan(attachment), ('system app /d/file.pdf', false, false));
      });

      test('a document that is not here does nothing', () {
        expect(_plan(_attachment()), ('nothing', false, false));
      });

      test('an own video without a transfer does nothing', () {
        expect(_plan(_attachment(mime: 'video/mp4', own: true)),
            ('nothing', false, false));
      });

      test('an incoming picture downloads and waits', () {
        expect(_plan(_attachment(mime: 'image/png')), ('nothing', true, true));
      });

      test('a picture already downloading only waits', () {
        final attachment = _attachment(
            mime: 'image/png', view: _view(AttachmentState.downloading));
        expect(_plan(attachment), ('nothing', false, true));
      });
    });

    group('resolvePendingOpen', () {
      test('the file arrived', () {
        final attachment = _attachment(
            mime: 'image/png',
            view: _view(AttachmentState.available, localPath: '/d/pic.png'));
        expect(_pending(attachment), 'show file:///d/pic.png');
      });

      test('the file is still downloading', () {
        final attachment =
            _attachment(view: _view(AttachmentState.downloading));
        expect(_pending(attachment), 'none');
      });

      for (final state in [AttachmentState.failed, AttachmentState.cancelled]) {
        test('the transfer ${state.name}', () {
          expect(_pending(_attachment(view: _view(state))), 'dropped');
        });
      }
    });
  });
}
