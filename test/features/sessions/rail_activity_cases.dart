import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/features/sessions/rail_activity.dart';
import 'package:mosh/src/rust/channel_runtime/types.dart' show ChannelSnapshot;
import 'package:mosh/src/rust/message_deletion/types.dart';
import 'package:mosh/src/rust/private_group_runtime.dart' show GroupSnapshot;
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';

import '../../support/conversation_cases.dart' show testAttachment;
import '../../support/message_builders.dart';

/// A DM message [from] someone, sent at [at] when given.
ChatMessage said(String from, String body, [int? at]) => TestMessages.dm(
    fromDevice: from,
    body: body,
    sentAtMs: at == null ? null : BigInt.from(at));

/// A message removed for everyone, by an [administrator] when one is named.
ChatMessage deletedMessage(int at, {String? administrator}) => ChatMessage(
    fromDevice: 'Alice',
    body: '',
    sentAtMs: BigInt.from(at),
    metadata: MessageMetadata(
        canDeleteForEveryone: false,
        localOnly: false,
        deletion: DeletionMarker(
            scope: DeleteScope.forEveryone,
            status: DeletionStatus.confirmed,
            administrator: administrator)));

/// What [RailActivity] picked as the latest message, as one value.
({String? text, String? sender, bool own, BigInt? sentAtMs, bool deleted})
    _latest(RailActivity a) => (
          text: a.text,
          sender: a.sender,
          own: a.own,
          sentAtMs: a.sentAtMs,
          deleted: a.deletion != null,
        );

RailActivity _dmActivity(List<ChatMessage> messages) =>
    RailActivity.dm(TestSnapshots.dm(sessionId: 'dm', messages: messages));

/// A channel this device reads, holding one message sent from the device
/// with fingerprint [from].
ChannelSnapshot _channelWith(String from) => TestSnapshots.channel(
        name: 'general',
        deviceFingerprint: 'self',
        messages: [
          TestMessages.channel(
              fromDevice: 'Bob', fromFingerprint: from, body: 'hi'),
        ]);

/// The same for a group.
GroupSnapshot _groupWith(String from) =>
    TestSnapshots.group(groupId: 'group', deviceFingerprint: 'self', messages: [
      TestMessages.group(
          fromDevice: 'Charlie', fromFingerprint: from, body: 'hi'),
    ]);

void main() {
  group('RailActivity', () {
    group('dm', () {
      test('no messages', () {
        expect(_latest(_dmActivity(const [])), (
          text: null,
          sender: null,
          own: false,
          sentAtMs: null,
          deleted: false
        ));
      });

      test('the newer of two messages', () {
        final activity =
            _dmActivity([said('Alice', 'old', 1), said('Alice', 'new', 2)]);
        expect(_latest(activity), (
          text: 'new',
          sender: 'Alice',
          own: false,
          sentAtMs: BigInt.two,
          deleted: false
        ));
      });

      test('an older message after a newer one', () {
        final activity =
            _dmActivity([said('Alice', 'new', 2), said('Alice', 'old', 1)]);
        expect(_latest(activity).text, 'new');
      });

      test('two messages at one time', () {
        final activity = _dmActivity(
            [said('Alice', 'first', 1), said('Alice', 'second', 1)]);
        expect(_latest(activity).text, 'second');
      });

      test('a later control event without text', () {
        final activity =
            _dmActivity([said('me', 'hello', 20), said('Alice', '', 100)]);
        expect(_latest(activity), (
          text: 'hello',
          sender: 'me',
          own: true,
          sentAtMs: BigInt.from(20),
          deleted: false
        ));
      });

      test('undated messages around a dated one', () {
        final activity = _dmActivity([
          said('Alice', 'undated'),
          said('me', 'dated', 1),
          said('Alice', 'another undated'),
        ]);
        expect(_latest(activity).text, 'dated');
      });

      test('only undated messages', () {
        final activity =
            _dmActivity([said('Alice', 'first'), said('Alice', 'second')]);
        expect(_latest(activity), (
          text: 'second',
          sender: 'Alice',
          own: false,
          sentAtMs: null,
          deleted: false
        ));
      });

      test('a message over several lines', () {
        final activity = _dmActivity([said('Alice', 'first\n  message', 1)]);
        expect(_latest(activity).text, 'first message');
      });

      test('an attachment without text', () {
        final activity = _dmActivity([
          TestMessages.dm(
              fromDevice: 'me',
              body: '',
              attachment: testAttachment(attachmentId: 'attachment')),
        ]);
        expect(_latest(activity).text, 'report.pdf');
      });

      test('a deleted latest message', () {
        final activity =
            _dmActivity([said('Alice', 'earlier text', 1), deletedMessage(2)]);
        expect(_latest(activity), (
          text: null,
          sender: 'Alice',
          own: false,
          sentAtMs: BigInt.two,
          deleted: true
        ));
      });

      test('every sender once', () {
        final activity = _dmActivity([
          said('Alice', 'a', 1),
          said('me', 'b', 2),
          said('Alice', 'c', 3),
        ]);
        expect(activity.participantNames, 'Alice me');
      });

      test('a phrase said over two lines', () {
        final activity = _dmActivity([said('Alice', 'channel\nnews', 1)]);
        expect(activity.mentions('channel news'), isTrue);
      });

      test('a phrase never said', () {
        final activity = _dmActivity([said('Alice', 'channel news', 1)]);
        expect(activity.mentions('never said'), isFalse);
      });
    });

    group('channel', () {
      test('a message from this device', () {
        expect(RailActivity.channel(_channelWith('self')).own, isTrue);
      });

      test('a message from another device', () {
        expect(RailActivity.channel(_channelWith('bob')).own, isFalse);
      });
    });

    group('group', () {
      test('a message from this device', () {
        expect(RailActivity.group(_groupWith('self')).own, isTrue);
      });

      test('a message from another device', () {
        expect(RailActivity.group(_groupWith('charlie')).own, isFalse);
      });
    });
  });
}
