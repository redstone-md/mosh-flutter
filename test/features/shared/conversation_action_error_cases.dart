// What a failed conversation action says: the kind of a bridge error picks
// the sentence, and the runtime's own text shows only where the kind alone
// says nothing.
import 'package:flutter/services.dart' show PlatformException;
import 'package:flutter/widgets.dart' show Locale;
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/shared/conversation_action_error.dart';
import 'package:mosh/src/rust/api/conversation_bridge.dart';

const _detail = 'runtime diagnostic text';

final _l = lookupAppLocalizations(const Locale('en'));

String _describe(ConversationBridgeErrorKind kind) =>
    ConversationActionError.bridge(kind, _detail).describe(_l);

void main() {
  group('of', () {
    test('a bridge error keeps its kind and its text', () {
      final error = ConversationActionError.of(ConversationBridgeError(
          kind: ConversationBridgeErrorKind.transfer, message: _detail));

      expect((error.kind, error.message),
          (ConversationBridgeErrorKind.transfer, _detail));
    });

    test('a platform error is its message, without a kind', () {
      final error = ConversationActionError.of(
          PlatformException(code: 'mic', message: 'Microphone busy'));

      expect((error.kind, error.message), (null, 'Microphone busy'));
    });
  });

  group('describe', () {
    test('a ready-made text', () {
      expect(
          const ConversationActionError.text('Microphone unavailable')
              .describe(_l),
          'Microphone unavailable');
    });

    test('invalid input, with the runtime text', () {
      expect(_describe(ConversationBridgeErrorKind.invalidInput),
          'That was not accepted: runtime diagnostic text');
    });

    test('an internal error, with the runtime text', () {
      expect(
          _describe(ConversationBridgeErrorKind.internal),
          'Unable to complete that. Restart Mosh if it keeps happening. '
          'Details: runtime diagnostic text');
    });

    final ownWording = {
      ConversationBridgeErrorKind.unavailable: _l.chatActionErrorUnavailable,
      ConversationBridgeErrorKind.notReady: _l.chatActionErrorNotReady,
      ConversationBridgeErrorKind.missingConversation:
          _l.chatActionErrorMissingConversation,
      ConversationBridgeErrorKind.missingMessage:
          _l.chatActionErrorMissingMessage,
      ConversationBridgeErrorKind.missingAttachment:
          _l.chatActionErrorMissingAttachment,
      ConversationBridgeErrorKind.transfer: _l.chatActionErrorTransfer,
      ConversationBridgeErrorKind.payloadTooLarge:
          _l.chatActionErrorPayloadTooLarge,
      ConversationBridgeErrorKind.persistence: _l.chatActionErrorPersistence,
      ConversationBridgeErrorKind.needsRejoin: _l.chatActionErrorNeedsRejoin,
      ConversationBridgeErrorKind.revoked: _l.chatActionErrorRevoked,
      ConversationBridgeErrorKind.permissionDenied: _l.chatNamePermissionDenied,
    };
    test('every kind has a wording', () {
      expect({
        ConversationBridgeErrorKind.invalidInput,
        ConversationBridgeErrorKind.internal,
        ...ownWording.keys,
      }, ConversationBridgeErrorKind.values.toSet());
    });

    for (final MapEntry(key: kind, value: wording) in ownWording.entries) {
      test('${kind.name}, in its own words', () {
        expect(_describe(kind), wording);
      });
    }
  });
}
