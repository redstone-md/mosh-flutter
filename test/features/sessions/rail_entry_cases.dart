import 'package:flutter/material.dart'
    show DefaultMaterialLocalizations, Locale;
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/sessions/rail_entry.dart';
import 'package:mosh/src/gateway/conversation_target.dart'
    show ConversationKind;
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';

import '../../support/message_builders.dart';
import '../../support/sessions_messages.dart';

final _l = lookupAppLocalizations(const Locale('en'));
const _m = DefaultMaterialLocalizations();

DmRailEntry _dm(String id, List<ChatMessage> messages,
        {String peer = 'Alice',
        String? revokedOrgName,
        String? personalName}) =>
    DmRailEntry(
        TestSnapshots.dm(
            sessionId: id, peerDisplayName: peer, messages: messages),
        revokedOrgName: revokedOrgName,
        personalName: personalName);

ChannelRailEntry _channel(String name, {String? body, int at = 30}) =>
    ChannelRailEntry(TestSnapshots.channel(
        name: name,
        topic: 'chatter',
        deviceFingerprint: 'self',
        messages: [
          if (body != null)
            TestMessages.channel(
                fromDevice: 'Bob',
                fromFingerprint: 'bob',
                body: body,
                sentAtMs: BigInt.from(at)),
        ]));

GroupRailEntry _group(String id, {String? body, String from = 'charlie'}) =>
    GroupRailEntry(TestSnapshots.group(
        groupId: id,
        label: 'Crew',
        deviceFingerprint: 'self',
        memberCount: BigInt.from(3),
        messages: [
          if (body != null)
            TestMessages.group(
                fromDevice: 'Charlie',
                fromFingerprint: from,
                body: body,
                sentAtMs: BigInt.from(10)),
        ]));

/// One chat of each kind, with a message from someone in each.
final _everyKind = [
  _dm('dm', [said('me', 'first message', 20)]),
  _channel('general', body: 'channel news'),
  _group('group', body: 'group news'),
];

List<String> _keys(List<RailEntry> entries) =>
    [for (final entry in entries) entry.ref.key];

void main() {
  group('RailEntry', () {
    group('preview', () {
      test('no messages', () {
        expect(_dm('dm', const []).preview(_l), isNull);
      });

      test('a deleted message', () {
        expect(_dm('dm', [deletedMessage(2)]).preview(_l), 'Message deleted');
      });

      test('a message deleted by an administrator', () {
        expect(_dm('dm', [deletedMessage(2, administrator: 'Ann')]).preview(_l),
            'Message deleted by administrator Ann');
      });

      test('your own message', () {
        expect(_dm('dm', [said('me', 'hi', 1)]).preview(_l), 'You: hi');
      });

      test("a contact's message in a DM", () {
        expect(_dm('dm', [said('Alice', 'hi', 1)]).preview(_l), 'hi');
      });

      test("someone's message in a channel", () {
        expect(_channel('general', body: 'channel news').preview(_l),
            'Bob: channel news');
      });

      test("someone's message in a group", () {
        expect(_group('group', body: 'group news').preview(_l),
            'Charlie: group news');
      });
    });

    group('subtitle', () {
      test('a DM with no messages', () {
        expect(_dm('dm', const []).subtitle(_l), 'Connected');
      });

      test('a DM with a message', () {
        expect(_dm('dm', [said('Alice', 'hi', 1)]).subtitle(_l), 'hi');
      });

      test('a DM whose contact left the org', () {
        final entry =
            _dm('dm', [said('Alice', 'hi', 1)], revokedOrgName: 'Night shift');
        expect(entry.subtitle(_l), 'No longer in Night shift');
      });

      test('a channel with no messages', () {
        expect(_channel('general').subtitle(_l), 'chatter');
      });

      test('a channel with a message', () {
        expect(_channel('general', body: 'news').subtitle(_l), 'Bob: news');
      });

      test('a group with no messages', () {
        expect(_group('group').subtitle(_l), '3 members');
      });

      test('a group with a message', () {
        expect(_group('group', body: 'news').subtitle(_l), 'Charlie: news');
      });
    });

    group('timestamp', () {
      // Local times, like the row's own clock.
      final now = DateTime(2026, 11, 30, 18, 45);
      String? at(DateTime sent) =>
          _dm('dm', [said('Alice', 'hi', sent.millisecondsSinceEpoch)])
              .timestamp(_m, now: now);

      test('no messages', () {
        expect(_dm('dm', const []).timestamp(_m, now: now), isNull);
      });

      test('earlier today', () {
        expect(at(DateTime(2026, 11, 30, 9, 5)), '9:05 AM');
      });

      test('the first minute of today', () {
        expect(at(DateTime(2026, 11, 30)), '12:00 AM');
      });

      test('the last minute of yesterday', () {
        expect(at(DateTime(2026, 11, 29, 23, 59)), 'Nov 29, 2026');
      });

      test('the same day of another month', () {
        expect(at(DateTime(2026, 10, 30, 9, 5)), 'Oct 30, 2026');
      });

      test('the same date of another year', () {
        expect(at(DateTime(2025, 11, 30, 9, 5)), 'Nov 30, 2025');
      });
    });
  });

  group('recentRailEntries', () {
    test('newest activity first', () {
      final rows = recentRailEntries(_everyKind.reversed.toList(), _l);
      expect(_keys(rows), ['channel:general', 'dm:dm', 'group:group']);
    });

    // The sort meets each pair in one order only, so each order of a pair
    // is an example of its own.
    final undated = _dm('a', [said('Alice', 'undated')]);
    final dated = _dm('b', [said('Alice', 'dated', 1)]);
    final empty = _dm('a', const []);
    final attached = _dm('z', [
      sentReport(),
    ]);

    test('an undated chat listed before a dated one', () {
      expect(recentRailEntries([undated, dated], _l), [dated, undated]);
    });

    test('a dated chat listed before an undated one', () {
      expect(recentRailEntries([dated, undated], _l), [dated, undated]);
    });

    test('an empty chat listed before one with a message', () {
      expect(recentRailEntries([empty, attached], _l), [attached, empty]);
    });

    test('a chat with a message listed before an empty one', () {
      expect(recentRailEntries([attached, empty], _l), [attached, empty]);
    });

    test('two empty chats', () {
      final b = _dm('b', const []);
      final a = _dm('a', const []);
      expect(recentRailEntries([b, a], _l), [a, b]);
    });

    test('two chats at one time', () {
      final b = _dm('b', [said('Alice', 'hi', 5)]);
      final a = _dm('a', [said('Alice', 'hi', 5)]);
      expect(recentRailEntries([b, a], _l), [a, b]);
    });

    test('a search by name in another case with spaces around it', () {
      expect(_keys(recentRailEntries(_everyKind, _l, query: ' ALICE ')),
          ['dm:dm']);
    });

    test('a search by someone who wrote in a channel', () {
      expect(_keys(recentRailEntries(_everyKind, _l, query: 'bob')),
          ['channel:general']);
    });

    test('a search by group label', () {
      expect(_keys(recentRailEntries(_everyKind, _l, query: 'crew')),
          ['group:group']);
    });

    test('a search by what was said, in another case', () {
      expect(_keys(recentRailEntries(_everyKind, _l, query: 'Channel NEWS')),
          ['channel:general']);
    });

    test('a search that matches nothing', () {
      expect(recentRailEntries(_everyKind, _l, query: 'never said'), isEmpty);
    });

    test('a search by an attachment name', () {
      final attached = _dm('z', [
        sentReport(),
      ]);
      expect(recentRailEntries([attached], _l, query: 'report'), isEmpty);
    });

    test('a kind', () {
      expect(
          _keys(
              recentRailEntries(_everyKind, _l, kind: ConversationKind.group)),
          ['group:group']);
    });

    test('a search outside the chosen kind', () {
      expect(
          recentRailEntries(_everyKind, _l,
              query: 'Charlie', kind: ConversationKind.dm),
          isEmpty);
    });

    group('a renamed DM', () {
      final renamed =
          _dm('canonical-42', const [], peer: 'Alice', personalName: 'Family');

      for (final (name, query) in [
        ('by its id', 'canonical-42'),
        ('by its original name', 'Alice'),
        ('by its personal name', 'Family'),
      ]) {
        test(name, () {
          expect(recentRailEntries([renamed], _l, query: query), [renamed]);
        });
      }
    });
  });
}
