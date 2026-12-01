// Which mark stands beside a message's time.
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/conversation_message_mark.dart';
import 'package:mosh/src/features/conversation/conversation_snapshot.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/outbound_delivery.dart';

DeliveryMark _mark({
  bool own = true,
  MessageDeliveryStatus? status,
  bool? read,
  ConversationKind kind = ConversationKind.dm,
}) =>
    DeliveryMark(
      ConversationMessage(
        fromDevice: 'alice',
        body: 'hello',
        own: own,
        deliveryStatus: status,
        read: read,
      ),
      kind,
    );

/// A mark as plain values, so a test compares it whole.
(MessageDeliveryStatus?, {bool ticks, bool failed, bool shown}) _seen(
        DeliveryMark mark) =>
    (mark.status, ticks: mark.ticks, failed: mark.failed, shown: mark.shown);

void main() {
  group('DeliveryMark', () {
    test('an own delivered DM message', () {
      expect(_seen(_mark(status: MessageDeliveryStatus.delivered)), (
        MessageDeliveryStatus.delivered,
        ticks: true,
        failed: false,
        shown: true
      ));
    });

    test('an own file the counterpart read, with no delivery status', () {
      expect(_seen(_mark(read: true)), (
        MessageDeliveryStatus.delivered,
        ticks: true,
        failed: false,
        shown: true
      ));
    });

    test('a read receipt over a failed status', () {
      expect(_seen(_mark(status: MessageDeliveryStatus.failed, read: true)), (
        MessageDeliveryStatus.delivered,
        ticks: true,
        failed: false,
        shown: true
      ));
    });

    test('an own message with no status yet', () {
      expect(_seen(_mark()), (null, ticks: false, failed: false, shown: false));
    });

    test('an own message that failed', () {
      expect(_seen(_mark(status: MessageDeliveryStatus.failed)), (
        MessageDeliveryStatus.failed,
        ticks: false,
        failed: true,
        shown: true
      ));
    });

    test("a counterpart's delivered and read message", () {
      expect(
          _seen(_mark(
              own: false, status: MessageDeliveryStatus.delivered, read: true)),
          (
            MessageDeliveryStatus.delivered,
            ticks: false,
            failed: false,
            shown: false
          ));
    });

    test("a counterpart's failed message", () {
      expect(_seen(_mark(own: false, status: MessageDeliveryStatus.failed)), (
        MessageDeliveryStatus.failed,
        ticks: false,
        failed: false,
        shown: false
      ));
    });

    for (final kind in [ConversationKind.group, ConversationKind.channel]) {
      test('an own delivered ${kind.name} message', () {
        expect(
            _seen(_mark(status: MessageDeliveryStatus.delivered, kind: kind)), (
          MessageDeliveryStatus.delivered,
          ticks: false,
          failed: false,
          shown: false
        ));
      });

      test('an own failed ${kind.name} message', () {
        expect(_seen(_mark(status: MessageDeliveryStatus.failed, kind: kind)), (
          MessageDeliveryStatus.failed,
          ticks: false,
          failed: true,
          shown: true
        ));
      });
    }
  });
}
