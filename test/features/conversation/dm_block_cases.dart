// Block on a personal chat (ADR 0056): the counterpart can no longer write
// through the contact address and the chat closes. It asks first, like
// Delete, and leaves the chat only once the block has happened.
//
// These use the real router, because a confirmed block navigates away.
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/dm_screen.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/routing/mosh_shell.dart' show ChatPaneWelcome;
import 'package:mosh/src/rust/api/contact_address.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import '../../support/message_builders.dart';
import '../../support/pump_route.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';

const _chat = 'chat-1';

void main() {
  late ScriptableGateway gateway;
  late ScriptableBridge bridge;

  setUp(() {
    gateway = ScriptableGateway();
    bridge = ScriptableBridge(conversations: gateway.conversations);
  });

  Future<AppLocalizations> pumpChat(WidgetTester tester) async {
    tester.view
      ..physicalSize = const Size(1280, 1100)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    gateway.seedSessions([
      TestSnapshots.dm(
          sessionId: _chat, peerDisplayName: 'Боря', peerAccountId: 'moss-bob')
    ]);
    await pumpRoute(tester, AppRoutes.dmFor(_chat), overrides: [
      bridgeFacadeProvider.overrideWithValue(bridge),
      gatewayProvider.overrideWithValue(gateway),
    ]);
    return AppLocalizations.of(tester.element(find.byType(DmScreen)))!;
  }

  Future<void> openMenu(WidgetTester tester) async {
    await tester.tap(find.byTooltip('More chat actions'));
    await tester.pumpAndSettle();
  }

  /// Picks Block in the menu and answers the question: [confirm] or cancel.
  Future<void> block(WidgetTester tester, AppLocalizations l,
      {required bool confirm}) async {
    await openMenu(tester);
    await tester.tap(find.text(l.contactRequestBlock));
    await tester.pumpAndSettle();
    expect(find.text(l.contactRequestBlockTitle('Боря')), findsOneWidget);
    await tester.tap(confirm
        ? find.widgetWithText(FilledButton, l.contactRequestBlock)
        : find.widgetWithText(TextButton, l.dialogCancel));
    await tester.pumpAndSettle();
  }

  testWidgets('Block asks first and cancelling keeps the chat', (tester) async {
    final l = await pumpChat(tester);

    await block(tester, l, confirm: false);

    expect(bridge.countOf(BridgeMethod.blockContactChat), 0);
    expect(find.byType(DmScreen), findsOneWidget);
  });

  testWidgets('a confirmed block closes the chat and leaves it',
      (tester) async {
    final l = await pumpChat(tester);

    await block(tester, l, confirm: true);

    expect(bridge.argValues<String>(BridgeMethod.blockContactChat, 'sessionId'),
        [_chat]);
    expect(find.byType(DmScreen), findsNothing);
    expect(find.byType(ChatPaneWelcome), findsOneWidget);
  });

  testWidgets('a failed block keeps the chat and says why', (tester) async {
    final l = await pumpChat(tester);
    bridge.failNext(BridgeMethod.blockContactChat,
        error: const ContactAddressFailure(
            kind: ContactAddressErrorKind.failed, message: 'Moss is offline'));

    await block(tester, l, confirm: true);

    expect(find.byType(DmScreen), findsOneWidget);
    expect(find.text('Moss is offline'), findsOneWidget);
  });
}
