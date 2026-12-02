import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/dm_screen.dart';
import 'package:mosh/src/features/onboarding/chat_create_step.dart';
import 'package:mosh/src/features/onboarding/start/start_menu.dart';
import 'package:mosh/src/features/onboarding/invite_result.dart';
import 'package:mosh/src/features/shared/confirm_dialog.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';
import 'package:mosh/src/state/conversation_providers.dart';

import '../../support/start_menu.dart';
import '../../support/scriptable_bridge.dart';

InviteCreated _invite(String id) => InviteCreated(
    inviteUri: 'mosh://invite?session=$id',
    sessionId: id,
    meshId: 'mesh',
    fingerprint: 'aabbccdd',
    listenAddress: '127.0.0.1:8765');

Finder _uri(String uri) => find.byWidgetPredicate(
    (widget) => widget is SelectableText && widget.data == uri);

Finder _card(String uri) =>
    find.ancestor(of: _uri(uri), matching: find.byType(InviteResult));

List<String> _shownUris(WidgetTester tester) => tester
    .widgetList<InviteResult>(find.byType(InviteResult))
    .map((card) => card.uri)
    .toList();

void main() {
  testWidgets('Back during Open keeps the start menu after native completion',
      (tester) async {
    final invite = _invite('alice');
    final bridge = ScriptableBridge()..seedPendingInvites([invite]);
    final opened = Completer<SessionSnapshot>();
    bridge.respondNext(BridgeMethod.openSession, opened.future);
    await pumpStartStep(tester, 'Start a private chat', bridge: bridge);
    await tester.ensureVisible(find.text('Open chat'));
    await tester.tap(find.text('Open chat'));
    await tester.pump();
    // Open chat sits below the address card, so Back scrolled out of view.
    await tester.ensureVisible(find.text('Back'));
    await tester.tap(find.text('Back').hitTestable());
    await tester.pump();
    opened.complete(bridge.conversations.sessions[invite.sessionId]!);
    await tester.pumpAndSettle();
    expect(find.byType(StartMenu), findsOneWidget);
    expect(find.byType(DmScreen), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
      'saved invitations survive a fresh flow and replace independently',
      (tester) async {
    final first = _invite('alice');
    final second = _invite('bob');
    final bridge = ScriptableBridge()..seedPendingInvites([first, second]);
    await pumpStartStep(tester, 'Start a private chat', bridge: bridge);
    expect(find.text('Saved invitations'), findsOneWidget);
    expect(find.byType(InviteResult), findsNWidgets(2));
    expect(find.text('Create new invitation'), findsOneWidget);
    final replace = find.descendant(
        of: _card(first.inviteUri), matching: find.text('Replace link'));
    await tester.ensureVisible(replace);
    await tester.tap(replace);
    await tester.pumpAndSettle();
    expect(bridge.lastCall(BridgeMethod.replaceInvite)?.args['sessionId'],
        'alice');
    expect(find.byType(InviteResult), findsNWidgets(2));
    expect(_uri(first.inviteUri), findsNothing);
    expect(_uri(second.inviteUri), findsOneWidget);
    expect(bridge.countOf(BridgeMethod.createPendingInvite), 0);
    expect((await bridge.listSessions()).sessions, isEmpty);
  });

  testWidgets('a new invitation is listed first, above the saved ones',
      (tester) async {
    final saved = _invite('alice');
    final bridge = ScriptableBridge()..seedPendingInvites([saved]);
    await pumpStartStep(tester, 'Start a private chat', bridge: bridge);
    await tester.tap(find.text('Create new invitation'));
    await tester.pumpAndSettle();
    final shown = _shownUris(tester);
    expect(shown, hasLength(2));
    expect(shown.last, saved.inviteUri);
  });

  testWidgets('Delete withdraws only the confirmed invitation', (tester) async {
    final deleted = _invite('alice');
    final kept = _invite('bob');
    final bridge = ScriptableBridge()..seedPendingInvites([deleted, kept]);
    await pumpStartStep(tester, 'Start a private chat', bridge: bridge);
    final delete = find.descendant(
        of: _card(deleted.inviteUri), matching: find.text('Delete'));
    await tester.ensureVisible(delete);
    await tester.tap(delete);
    await tester.pumpAndSettle();
    await tester.tap(find.descendant(
        of: find.byType(ConfirmDialog), matching: find.text('Delete')));
    await tester.pumpAndSettle();
    expect(bridge.lastCall(BridgeMethod.deletePendingInvite)?.args['sessionId'],
        'alice');
    expect(_shownUris(tester), [kept.inviteUri]);
  });

  testWidgets('Delete of an invitation someone just used keeps the chat',
      (tester) async {
    final invite = _invite('alice');
    final bridge = ScriptableBridge()..seedPendingInvites([invite]);
    await pumpStartStep(tester, 'Start a private chat', bridge: bridge);
    await tester.ensureVisible(find.text('Delete'));
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    // The counterpart joins while the confirmation is open.
    bridge.conversations.pendingInvites.remove(invite.sessionId);
    bridge.conversations.hiddenSessions.remove(invite.sessionId);
    await tester.tap(find.descendant(
        of: find.byType(ConfirmDialog), matching: find.text('Delete')));
    await tester.pumpAndSettle();
    expect(find.textContaining('already joined'), findsOneWidget);
    expect(find.byType(InviteResult), findsNothing);
    final container =
        ProviderScope.containerOf(tester.element(find.byType(ChatCreateStep)));
    final rail = container
        .read(conversationListProvider(ConversationKind.dm))
        .value as DmConversationList;
    expect(rail.snapshot.sessions.single.sessionId, 'alice');
    await tester.pumpAndSettle(const Duration(seconds: 5));
  });

  testWidgets('cancelling Delete keeps the invitation', (tester) async {
    final invite = _invite('alice');
    final bridge = ScriptableBridge()..seedPendingInvites([invite]);
    await pumpStartStep(tester, 'Start a private chat', bridge: bridge);
    await tester.ensureVisible(find.text('Delete'));
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(bridge.countOf(BridgeMethod.deletePendingInvite), 0);
    expect(_shownUris(tester), [invite.inviteUri]);
  });

  testWidgets('failed replacement retains the original invitation',
      (tester) async {
    final invite = _invite('alice');
    final bridge = ScriptableBridge()
      ..seedPendingInvites([invite])
      ..failNext(BridgeMethod.replaceInvite,
          error: StateError('replace failed'));
    await pumpStartStep(tester, 'Start a private chat', bridge: bridge);
    await tester.ensureVisible(find.text('Replace link'));
    await tester.tap(find.text('Replace link'));
    await tester.pumpAndSettle();
    expect(_uri(invite.inviteUri), findsOneWidget);
    expect(find.textContaining('replace failed'), findsOneWidget);
    expect(find.byType(InviteResult), findsOneWidget);
  });

  testWidgets(
      'leaving during Open never navigates the disposed creation screen',
      (tester) async {
    final invite = _invite('alice');
    final bridge = ScriptableBridge()..seedPendingInvites([invite]);
    final opened = Completer<SessionSnapshot>();
    bridge.respondNext(BridgeMethod.openSession, opened.future);
    final router =
        await pumpStartStep(tester, 'Start a private chat', bridge: bridge);
    await tester.ensureVisible(find.text('Open chat'));
    await tester.tap(find.text('Open chat'));
    await tester.pump();
    router.go(AppRoutes.join);
    await tester.pumpAndSettle();
    opened.complete(bridge.conversations.sessions[invite.sessionId]!);
    await tester.pumpAndSettle();
    expect(find.byType(DmScreen), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('existing DM list notifications refresh native saved invitations',
      (tester) async {
    final invite = _invite('alice');
    final bridge = ScriptableBridge()..seedPendingInvites([invite]);
    await pumpStartStep(tester, 'Start a private chat', bridge: bridge);
    final container =
        ProviderScope.containerOf(tester.element(find.byType(ChatCreateStep)));
    bridge.conversations.pendingInvites.clear();
    bridge.conversations.hiddenSessions.clear();
    await container
        .read(conversationListProvider(ConversationKind.dm).notifier)
        .refresh();
    await tester.pumpAndSettle();
    expect(find.byType(InviteResult), findsNothing);
    expect(find.text('Create invite link'), findsOneWidget);
  });

  testWidgets('long URI copies in full', (tester) async {
    final uri = 'mosh://invite?${List.filled(300, 'abcdef').join()}';
    String? copied;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') {
        copied = (call.arguments as Map?)?['text'] as String?;
      }
      return null;
    });
    addTearDown(() => TestDefaultBinaryMessengerBinding
        .instance.defaultBinaryMessenger
        .setMockMethodCallHandler(SystemChannels.platform, null));
    final invite = _invite('alice');
    final bridge = ScriptableBridge()
      ..seedPendingInvites([
        InviteCreated(
            inviteUri: uri,
            sessionId: invite.sessionId,
            meshId: invite.meshId,
            fingerprint: invite.fingerprint,
            listenAddress: invite.listenAddress)
      ]);
    await pumpStartStep(tester, 'Start a private chat', bridge: bridge);
    await tester.ensureVisible(find.text('Copy link'));
    await tester.tap(find.text('Copy link'));
    await tester.pumpAndSettle();
    expect(copied, uri);
  });
}
