// The question asked before leaving or blocking a conversation: its words
// follow the kind, and a conversation with no readable name never shows its
// raw id.
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/conversation_leave_prompt.dart';
import 'package:mosh/src/features/conversation/conversation_snapshot.dart';
import 'package:mosh/src/gateway/conversation_target.dart';

import '../../support/message_builders.dart';

const _dm = DmTarget('session-raw-id');
const _group = GroupTarget('group-raw-id');

const _deleteChatBody = 'Saved history for this private chat will be removed '
    'from this device. You cannot undo this.';
const _leaveGroupBody = 'Saved group history will be removed from this '
    'device. You will need a new invite to rejoin.';

DmConversation _dmWith(String peerDisplayName) => DmConversation(
    _dm, TestSnapshots.dm(sessionId: _dm.id, peerDisplayName: peerDisplayName));

GroupConversation _groupWith(String? label) => GroupConversation(
    _group,
    TestSnapshots.group(
        groupId: _group.id,
        deviceFingerprint: 'fp-me',
        messages: const [],
        label: label));

(String, String, String, bool) _prompt(
    AnyConversationTarget target, ConversationSnapshot? snapshot) {
  final prompt = ConversationLeavePrompt.of(
      lookupAppLocalizations(const Locale('en')), target, snapshot);
  return (prompt.title, prompt.body, prompt.confirmLabel, prompt.destructive);
}

void main() {
  group('ConversationLeavePrompt', () {
    group('of', () {
      test('a DM with a named contact', () {
        expect(_prompt(_dm, _dmWith('Maya')),
            ('Delete chat with Maya?', _deleteChatBody, 'Delete chat', true));
      });

      test('a DM still loading', () {
        expect(_prompt(_dm, null),
            ('Delete this chat?', _deleteChatBody, 'Delete chat', true));
      });

      test('a DM whose contact has no name yet', () {
        expect(_prompt(_dm, _dmWith('')),
            ('Delete this chat?', _deleteChatBody, 'Delete chat', true));
      });

      test('a DM whose contact name is its session id', () {
        expect(_prompt(_dm, _dmWith(_dm.id)),
            ('Delete this chat?', _deleteChatBody, 'Delete chat', true));
      });

      test('a channel, which can be joined again', () {
        expect(_prompt(const ChannelTarget('photos'), null), (
          'Leave #photos?',
          'You will stop receiving new messages from this public '
              'channel until you join it again.',
          'Leave channel',
          false
        ));
      });

      test('a labelled group', () {
        expect(_prompt(_group, _groupWith('Squad')),
            ('Leave Squad?', _leaveGroupBody, 'Leave group', true));
      });

      test('a group still loading', () {
        expect(_prompt(_group, null),
            ('Leave this group?', _leaveGroupBody, 'Leave group', true));
      });

      test('a group with no label', () {
        expect(_prompt(_group, _groupWith(null)),
            ('Leave this group?', _leaveGroupBody, 'Leave group', true));
      });

      test('a group whose label is blank', () {
        expect(_prompt(_group, _groupWith('  ')),
            ('Leave this group?', _leaveGroupBody, 'Leave group', true));
      });
    });

    group('block', () {
      const body = 'The chat and its history are removed from this device. '
          'This person can no longer write to you through your address and '
          'is not told about the block.';
      (String, String, String, bool) block(ConversationSnapshot? snapshot) {
        final prompt = ConversationLeavePrompt.block(
            lookupAppLocalizations(const Locale('en')), snapshot);
        return (
          prompt.title,
          prompt.body,
          prompt.confirmLabel,
          prompt.destructive
        );
      }

      test('names the contact', () {
        expect(block(_dmWith('Maya')), ('Block Maya?', body, 'Block', true));
      });

      test('never shows the raw session id', () {
        expect(block(_dmWith(_dm.id)),
            ('Block this person?', body, 'Block', true));
      });
    });
  });
}
