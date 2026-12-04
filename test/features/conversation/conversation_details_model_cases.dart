// What a conversation's details list and compare, worked out from its
// snapshot alone. The panel that draws them is in
// conversation_details_panel_cases.dart.
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/conversation_details_model.dart';
import 'package:mosh/src/features/conversation/conversation_snapshot.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/channel_runtime/types.dart' show ChannelMessage;
import 'package:mosh/src/rust/message_deletion/origin.dart';
import 'package:mosh/src/rust/message_deletion/types.dart';
import 'package:mosh/src/rust/private_group_runtime.dart'
    show GroupMessage, GroupNameChanged;

import '../../support/message_builders.dart';

final l = lookupAppLocalizations(const Locale('en'));

void main() {
  group('ConversationDetailsModel', () {
    group('fingerprint', () {
      test('a DM with a known fingerprint', () {
        final snapshot = DmConversation(const DmTarget('dm'),
            TestSnapshots.dm(sessionId: 'dm', fingerprint: '0011223344556677'));
        expect(ConversationDetailsModel(snapshot, l).fingerprint,
            '0011223344556677');
      });

      test('a DM whose fingerprint is not known yet', () {
        final snapshot = DmConversation(const DmTarget('dm'),
            TestSnapshots.dm(sessionId: 'dm', fingerprint: ''));
        expect(ConversationDetailsModel(snapshot, l).fingerprint, isNull);
      });

      test('a group, compared with its creator', () {
        final snapshot = GroupConversation(
            const GroupTarget('group'),
            TestSnapshots.group(
                groupId: 'group',
                deviceFingerprint: 'me',
                creatorFingerprint: 'creator',
                messages: const []));
        expect(ConversationDetailsModel(snapshot, l).fingerprint, 'creator');
      });

      test('a public channel', () {
        final snapshot = ChannelConversation(
            const ChannelTarget('general'),
            TestSnapshots.channel(
                name: 'general', deviceFingerprint: 'me', messages: const []));
        expect(ConversationDetailsModel(snapshot, l).fingerprint, isNull);
      });
    });

    group('participants', () {
      // A rename notice reaches the model as the runtime hands it over: with
      // no signed origin, and under the name the device had when it was
      // sent. Only an org group comes with a roster.
      GroupConversation renamedBy(List<String> roster) => GroupConversation(
          const GroupTarget('team'),
          TestSnapshots.group(
              groupId: 'team',
              deviceFingerprint: 'me',
              displayName: 'Alex',
              memberAccountIds: roster,
              messages: const [
                GroupMessage(
                    metadata: MessageMetadata(
                        canDeleteForEveryone: false, localOnly: true),
                    fromDevice: 'Old laptop',
                    fromFingerprint: 'me',
                    body: '',
                    nameChange: GroupNameChanged(name: 'Crew')),
              ]));

      test('a plain group the user renamed from an older device', () {
        expect(ConversationDetailsModel(renamedBy(const []), l).participants, [
          (identity: 'me', name: 'Alex', authenticated: true, own: true),
        ]);
      });

      test('a group with a signed message the user sent from an older device',
          () {
        final snapshot = GroupConversation(
            const GroupTarget('team'),
            TestSnapshots.group(
                groupId: 'team',
                deviceFingerprint: 'me',
                displayName: 'Alex',
                messages: const [
                  GroupMessage(
                      metadata: MessageMetadata(
                          canDeleteForEveryone: true,
                          localOnly: false,
                          origin: MessageOrigin(
                              conversation: 'group:team',
                              id: 'message',
                              contentHash: 'hash',
                              author: 'me',
                              signature: 'native-verified')),
                      fromDevice: 'Old laptop',
                      fromFingerprint: 'me',
                      body: 'hello'),
                ]));
        expect(ConversationDetailsModel(snapshot, l).participants, [
          (identity: 'me', name: 'Alex', authenticated: true, own: true),
        ]);
      });

      test('a public channel with an unsigned message marked as the user\'s',
          () {
        final snapshot = ChannelConversation(
            const ChannelTarget('general'),
            TestSnapshots.channel(
                name: 'general',
                deviceFingerprint: 'self',
                messages: const [
                  ChannelMessage(
                      fromDevice: 'Alex',
                      fromFingerprint: 'self',
                      body: 'hello',
                      metadata: MessageMetadata(
                          canDeleteForEveryone: false,
                          localOnly: true,
                          isOwn: true)),
                ]));
        expect(ConversationDetailsModel(snapshot, l).participants, [
          (identity: 'self', name: 'Alex', authenticated: false, own: false),
        ]);
      });

      test('a public channel with a signed message of a peer', () {
        final snapshot = ChannelConversation(
            const ChannelTarget('general'),
            TestSnapshots.channel(
                name: 'general',
                deviceFingerprint: 'self',
                messages: const [
                  ChannelMessage(
                      fromDevice: 'Alice',
                      fromFingerprint: 'peer',
                      body: 'hello',
                      metadata: MessageMetadata(
                          canDeleteForEveryone: false,
                          localOnly: false,
                          isOwn: false,
                          origin: MessageOrigin(
                              conversation: 'channel:general',
                              id: 'message',
                              contentHash: 'hash',
                              author: 'peer',
                              signature: 'native-verified'))),
                ]));
        expect(ConversationDetailsModel(snapshot, l).participants, [
          (identity: 'peer', name: 'Alice', authenticated: true, own: false),
        ]);
      });

      test('a public channel with a signed message of the user', () {
        final snapshot = ChannelConversation(
            const ChannelTarget('general'),
            TestSnapshots.channel(
                name: 'general',
                deviceFingerprint: 'self',
                messages: const [
                  ChannelMessage(
                      fromDevice: 'Alex',
                      fromFingerprint: 'self',
                      body: 'hello',
                      metadata: MessageMetadata(
                          canDeleteForEveryone: true,
                          localOnly: false,
                          isOwn: true,
                          origin: MessageOrigin(
                              conversation: 'channel:general',
                              id: 'message',
                              contentHash: 'hash',
                              author: 'self',
                              signature: 'native-verified'))),
                ]));
        expect(ConversationDetailsModel(snapshot, l).participants, [
          (identity: 'self', name: 'Alex', authenticated: true, own: true),
        ]);
      });

      test('an org group the user renamed from an older device', () {
        expect(
            ConversationDetailsModel(renamedBy(const ['peer', 'me']), l)
                .participants,
            [
              (identity: 'peer', name: 'peer', authenticated: true, own: false),
              (identity: 'me', name: 'Alex', authenticated: true, own: true),
            ]);
      });
    });
  });
}
