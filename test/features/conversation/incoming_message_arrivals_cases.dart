// Which messages of a feed count as just arrived.
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/conversation_message_arrivals.dart';
import 'package:mosh/src/features/conversation/conversation_snapshot.dart';

ConversationMessage _message(String? id, {bool own = false}) =>
    ConversationMessage(
        fromDevice: 'Alice', body: 'hi', own: own, messageId: id);

/// The ids, in order, of [messages] that [arrivals] counts as arrived.
List<String> _arrived(
        MessageArrivals arrivals, List<ConversationMessage> messages) =>
    [
      for (final m in messages)
        if (arrivals.arrived(messageKey(m))) m.messageId ?? 'no id'
    ];

void main() {
  final first = _message('m1');
  final incoming = _message('m2');

  group('MessageArrivals', () {
    group('reset', () {
      test('messages there when the feed opens', () {
        final arrivals = MessageArrivals()..reset([first]);
        expect(_arrived(arrivals, [first]), isEmpty);
      });

      test('a new arrival is forgotten by the next chat', () {
        final arrivals = MessageArrivals()
          ..reset([first])
          ..update([first, incoming])
          ..reset([incoming]);
        expect(_arrived(arrivals, [incoming]), isEmpty);
      });
    });

    group('update', () {
      test('an incoming message after the feed opened', () {
        final arrivals = MessageArrivals()
          ..reset([first])
          ..update([first, incoming]);
        expect(_arrived(arrivals, [first, incoming]), ['m2']);
      });

      test('a message the user sent', () {
        final own = _message('m2', own: true);
        final arrivals = MessageArrivals()
          ..reset([first])
          ..update([first, own]);
        expect(_arrived(arrivals, [first, own]), isEmpty);
      });

      test('an arrival on the next update', () {
        final arrivals = MessageArrivals()
          ..reset([first])
          ..update([first, incoming])
          ..update([first, incoming]);
        expect(_arrived(arrivals, [first, incoming]), isEmpty);
      });

      test('a message removed and shown again', () {
        final arrivals = MessageArrivals()
          ..reset([first, incoming])
          ..update([first])
          ..update([first, incoming]);
        expect(_arrived(arrivals, [first, incoming]), isEmpty);
      });
    });
  });

  group('messageKey', () {
    test('a message with an id', () {
      expect(messageKey(first), 'm1');
    });

    test('two equal messages without an id', () {
      expect(messageKey(_message(null)), isNot(messageKey(_message(null))));
    });
  });
}
