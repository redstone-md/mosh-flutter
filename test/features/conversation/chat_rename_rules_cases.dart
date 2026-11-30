// Who may rename a chat, and which names a rename takes.
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/chat_rename_rules.dart';
import 'package:mosh/src/features/sessions/rail_entry.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/private_group_runtime.dart' show GroupSnapshot;

import '../../support/gateway_snapshots.dart';
import '../../support/message_builders.dart';

GroupSnapshot _group({bool isAdmin = true, String state = 'ready'}) =>
    TestSnapshots.group(
        groupId: 'group',
        deviceFingerprint: 'fp-me',
        messages: const [],
        isAdmin: isAdmin,
        state: state);

void main() {
  group('groupOffersRename', () {
    test('an admin of a ready group', () {
      expect(groupOffersRename(_group()), isTrue);
    });

    test('a member of a ready group', () {
      expect(groupOffersRename(_group(isAdmin: false)), isFalse);
    });

    test('an admin of a group still joining', () {
      expect(groupOffersRename(_group(state: 'joining')), isFalse);
    });
  });

  group('chatRowOffersRename', () {
    test('a private chat', () {
      final entry = DmRailEntry(fakeSession(
          sessionId: 'dm',
          displayName: 'me',
          role: 'alice',
          fingerprint: 'fp',
          inviteUri: ''));
      expect(chatRowOffersRename(entry), isTrue);
    });

    test('a channel', () {
      final entry = ChannelRailEntry(TestSnapshots.channel(
          name: 'news', deviceFingerprint: 'fp-me', messages: const []));
      expect(chatRowOffersRename(entry), isTrue);
    });

    test('a group its admin may rename', () {
      expect(chatRowOffersRename(GroupRailEntry(_group())), isTrue);
    });

    test('a group the user is only a member of', () {
      expect(
          chatRowOffersRename(GroupRailEntry(_group(isAdmin: false))), isFalse);
    });
  });

  group('offersNameReset', () {
    test('a private chat with a personal name', () {
      expect(
          offersNameReset(const DmTarget('dm'), hasPersonalName: true), isTrue);
    });

    test('a channel with a personal name', () {
      expect(
          offersNameReset(const ChannelTarget('news'), hasPersonalName: true),
          isTrue);
    });

    test('a private chat with no personal name', () {
      expect(offersNameReset(const DmTarget('dm'), hasPersonalName: false),
          isFalse);
    });

    test('a group, whose name is shared', () {
      expect(offersNameReset(const GroupTarget('group'), hasPersonalName: true),
          isFalse);
    });
  });

  group('isValidChatName', () {
    test('a plain name', () {
      expect(isValidChatName('Family'), isTrue);
    });

    test('an empty name', () {
      expect(isValidChatName(''), isFalse);
    });

    test('64 characters', () {
      expect(isValidChatName('a' * 64), isTrue);
    });

    test('65 characters', () {
      expect(isValidChatName('a' * 65), isFalse);
    });

    test('64 emoji, 128 UTF-16 units', () {
      expect(isValidChatName('😀' * 64), isTrue);
    });

    test('65 emoji', () {
      expect(isValidChatName('😀' * 65), isFalse);
    });

    test('Cyrillic letters', () {
      expect(isValidChatName('Семья'), isTrue);
    });

    test('a tab inside', () {
      expect(isValidChatName('a\tb'), isFalse);
    });

    test('a unit separator, the last C0 control', () {
      expect(isValidChatName('a\u001fb'), isFalse);
    });

    test('a space, the first printable character', () {
      expect(isValidChatName('a b'), isTrue);
    });

    test('a tilde, the last character before DEL', () {
      expect(isValidChatName('a~b'), isTrue);
    });

    test('DEL, the first C1 control', () {
      expect(isValidChatName('a\u007fb'), isFalse);
    });

    test('the last C1 control', () {
      expect(isValidChatName('a\u009fb'), isFalse);
    });

    test('a no-break space, just past the C1 controls', () {
      expect(isValidChatName('a b'), isTrue);
    });

    test('a line separator', () {
      expect(isValidChatName('a b'), isFalse);
    });

    test('a paragraph separator', () {
      expect(isValidChatName('a b'), isFalse);
    });

    test('a narrow no-break space, between the two separators', () {
      expect(isValidChatName('a b'), isTrue);
    });
  });
}
