import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/conversation/conversation_details_model.dart';
import 'package:mosh/src/features/conversation/conversation_details_panel.dart';
import 'package:mosh/src/features/conversation/conversation_snapshot.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';
import 'package:mosh/src/rust/conversation/attachments.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import 'package:mosh/src/rust/channel_runtime/types.dart' show ChannelMessage;
import 'package:mosh/src/rust/private_group_runtime.dart'
    show GroupMessage, GroupNameChanged;
import 'package:mosh/src/rust/message_deletion/types.dart';
import 'package:mosh/src/rust/message_deletion/origin.dart';
import 'package:mosh/src/features/plus/plus_provider.dart';
import 'package:mosh/src/rust/plus/types.dart';
import '../../support/plus/fakes.dart';

import '../../support/message_builders.dart';
import '../../support/conversation_cases.dart'
    show testAttachment, testAttachmentView;
import '../../support/pump.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';

final l = lookupAppLocalizations(const Locale('en'));

void main() {
  test('a legacy message cannot replace an authenticated participant label',
      () {
    final snapshot = ChannelConversation(
        const ChannelTarget('general'),
        TestSnapshots.channel(
            name: 'general',
            deviceFingerprint: 'self',
            messages: [
              const ChannelMessage(
                  fromDevice: 'Verified sender',
                  fromFingerprint: 'peer',
                  body: 'hello',
                  metadata: MessageMetadata(
                      canDeleteForEveryone: true,
                      localOnly: false,
                      origin: MessageOrigin(
                          conversation: 'channel:general',
                          id: 'message',
                          contentHash: 'hash',
                          author: 'peer',
                          signature: 'native-verified'))),
              TestMessages.channel(
                  fromDevice: 'Forged later name',
                  fromFingerprint: 'peer',
                  body: 'legacy'),
            ]));
    final participant =
        ConversationDetailsModel(snapshot, l).participants.single;
    expect(participant.name, 'Verified sender');
    expect(participant.authenticated, isTrue);
  });
  testWidgets(
      'legacy channel participant labels cannot inherit paid or own badges',
      (tester) async {
    final source = TestSnapshots.channel(
        name: 'general',
        deviceFingerprint: 'self',
        messages: [
          TestMessages.channel(
              fromDevice: 'Forged paid name',
              fromFingerprint: 'paid-peer',
              body: 'hi'),
          TestMessages.channel(
              fromDevice: 'Forged own name',
              fromFingerprint: 'self',
              body: 'hi'),
        ]);
    final snapshot =
        ChannelConversation(const ChannelTarget('general'), source);
    final native = MemoryPlusCommands()
      ..current = PlusSnapshot(active: true, visible: true, peerBadges: [
        PlusPeerBadge(
            identity: 'channel:general:paid-peer',
            expiresAtMs: BigInt.from(1800057600000))
      ]);
    await pumpScreen(
        tester,
        Scaffold(
            body: SizedBox(
                width: 320,
                child: ConversationDetailsPanel(
                    target: snapshot.target,
                    async: AsyncData(snapshot),
                    onClose: () {},
                    onOpenAttachment: (_, __, ___) {}))),
        overrides: [
          plusConfigProvider
              .overrideWithValue(const PlusConfig(issuerKey: 'pin')),
          plusCommandsProvider.overrideWithValue(native),
          plusPollIntervalProvider.overrideWithValue(null),
          gatewayProvider
              .overrideWithValue(ScriptableGateway()..seedChannels([source])),
        ]);
    expect(find.text('Forged paid name'), findsOneWidget);
    expect(find.byIcon(MoshIcons.plusBadge), findsNothing);
  });
  test('DM details use runtime name, state and participants', () {
    final snapshot = DmConversation(
        const DmTarget('dm'),
        TestSnapshots.dm(
          sessionId: 'dm',
          peerDisplayName: 'Alice',
          state: DmSessionState.pending,
          deviceRevocation: DmDeviceRevocationState.revoked,
        ));
    final model = ConversationDetailsModel(snapshot, l);
    expect(model.title, 'Alice');
    expect(model.subtitle, contains('Waiting'));
    expect(model.participants.map((p) => p.name), ['me', 'Alice']);
    expect(model.knownAuthorsOnly, isFalse);
  });

  test('public channel lists known authors without claiming a roster or MLS',
      () {
    final snapshot = ChannelConversation(
        const ChannelTarget('general'),
        TestSnapshots.channel(
            name: 'general',
            deviceFingerprint: 'self',
            messages: [
              TestMessages.channel(
                  fromDevice: 'Alice', fromFingerprint: 'alice', body: 'hi'),
              TestMessages.channel(
                  fromDevice: 'Alice', fromFingerprint: 'alice', body: 'again'),
              TestMessages.channel(
                  fromDevice: 'Bob', fromFingerprint: 'bob', body: 'hello'),
            ]));
    final model = ConversationDetailsModel(snapshot, l);
    expect(model.title, '#general');
    expect(model.knownAuthorsOnly, isTrue);
    expect(model.participants.map((p) => p.name), ['Alice', 'Bob']);
  });

  test(
      'group uses actual roster identities and labels unknown identities honestly',
      () {
    final snapshot = GroupConversation(
        const GroupTarget('group'),
        TestSnapshots.group(
          groupId: 'group',
          label: 'Crew',
          deviceFingerprint: 'self',
          needsRejoin: true,
          memberPeerIds: ['alice', 'unidentified-member'],
          messages: [
            TestMessages.group(
                fromDevice: 'Alice', fromFingerprint: 'alice', body: 'hi'),
            TestMessages.group(
                fromDevice: 'Outside roster',
                fromFingerprint: 'other',
                body: 'old'),
          ],
        ));
    final model = ConversationDetailsModel(snapshot, l);
    expect(model.title, 'Crew');
    expect(model.knownAuthorsOnly, isFalse);
    expect(model.participants.map((p) => p.identity),
        ['alice', 'unidentified-member']);
    expect(model.participants.first.name, 'Alice');
  });

  testWidgets('files reuse download actions; the panel closes from its head',
      (tester) async {
    final file = testAttachment(attachmentId: 'file-1');
    final source =
        TestSnapshots.dm(sessionId: 'dm', peerDisplayName: 'Alice', messages: [
      TestMessages.dm(fromDevice: 'Alice', body: '', attachment: file),
      TestMessages.dm(fromDevice: 'Alice', body: '', attachment: file),
    ]);
    final snapshot = DmConversation(const DmTarget('dm'), source);
    final model = ConversationDetailsModel(snapshot, l);
    expect(model.files, hasLength(1));
    final gateway = ScriptableGateway()..seedSessions([source]);
    var closed = false;
    await pumpScreen(
        tester,
        Scaffold(
            body: SizedBox(
          width: 320,
          child: ConversationDetailsPanel(
              target: snapshot.target,
              async: AsyncData(snapshot),
              onClose: () => closed = true,
              onOpenAttachment: (_, view, own) {}),
        )),
        overrides: [
          gatewayProvider.overrideWithValue(gateway),
          bridgeFacadeProvider.overrideWithValue(
              ScriptableBridge(conversations: gateway.conversations)),
        ]);
    final download = find.byTooltip(l.attachmentDownload);
    await tester.ensureVisible(download);
    await tester.tap(download);
    await tester.pumpAndSettle();
    expect(gateway.countOf(GatewayMethod.downloadAttachment), 1);
    expect(find.text('report.pdf'), findsOneWidget);
    await tester.tap(find.byTooltip(l.dialogClose));
    await tester.pump();
    expect(closed, isTrue);
    expect(tester.takeException(), isNull);
  });
  for (final own in [true, false]) {
    testWidgets(
        'an own=$own available shared file opens with its row ownership',
        (tester) async {
      final file = testAttachment(attachmentId: 'downloaded');
      final view = testAttachmentView(
          attachmentId: 'downloaded',
          state: AttachmentState.available,
          localPath: '/tmp/report.pdf');
      final source = TestSnapshots.dm(sessionId: 'dm', messages: [
        TestMessages.dm(
            fromDevice: own ? 'me' : 'Alice', body: '', attachment: file),
      ], attachments: [
        view
      ]);
      final snapshot = DmConversation(const DmTarget('dm'), source);
      AttachmentView? opened;
      bool? openedOwn;
      final gateway = ScriptableGateway()..seedSessions([source]);
      await pumpScreen(
          tester,
          Scaffold(
              body: SizedBox(
            width: 320,
            child: ConversationDetailsPanel(
                target: snapshot.target,
                async: AsyncData(snapshot),
                onClose: () {},
                onOpenAttachment: (_, transfer, own) {
                  opened = transfer;
                  openedOwn = own;
                }),
          )),
          overrides: [
            gatewayProvider.overrideWithValue(gateway),
            bridgeFacadeProvider.overrideWithValue(
                ScriptableBridge(conversations: gateway.conversations)),
          ]);
      await tester.ensureVisible(find.text(file.fileName));
      await tester.tap(find.text(file.fileName));
      expect(opened, view);
      expect(openedOwn, own);
    });
  }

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
              memberPeerIds: roster,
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
