import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/chat_row_menu.dart';
import 'package:mosh/src/features/sessions/rail_entry.dart';
import 'package:mosh/src/rust/chat_names/types.dart';
import 'package:mosh/src/state/chat_names_provider.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import 'support/conversation_cases.dart';
import 'support/message_builders.dart';
import 'support/pump.dart';
import 'support/scriptable_bridge.dart';
import 'support/scriptable_gateway.dart';

// The core refuses personal names: every rename entry point is disabled.
// The enabled side is each surface's rename journey in
// chat_rename_menu_test.dart; the provider's states are in
// state/chat_names_provider_cases.dart.
class _Names extends ChatNamesNotifier {
  @override
  Future<ChatNameSnapshot> build() async =>
      const ChatNameSnapshot(entries: [], pending: true, canRename: false);
}

void main() {
  for (final testCase in conversationCases().take(2)) {
    testWidgets('${testCase.label} header follows canRename=false',
        (tester) async {
      final gateway = ScriptableGateway();
      await pumpScreen(tester, testCase.screen, overrides: [
        gatewayProvider.overrideWithValue(gateway),
        bridgeFacadeProvider.overrideWithValue(
            ScriptableBridge(conversations: gateway.conversations)),
        testCase.snapshotOverride(messages: const [], attachments: const []),
        chatNamesProvider.overrideWith(_Names.new),
      ]);
      await tester.tap(find.byTooltip('More chat actions'));
      await tester.pumpAndSettle();
      final button = tester.widget<MenuItemButton>(find.ancestor(
          of: find.text('Rename chat'), matching: find.byType(MenuItemButton)));
      expect(button.onPressed, isNull);
    });
  }

  testWidgets('list rename follows canRename=false', (tester) async {
    final gateway = ScriptableGateway();
    final entry = DmRailEntry(TestSnapshots.dm(sessionId: 'session'));
    await pumpScreen(
        tester,
        Scaffold(
            body: ChatRowMenu(
                entry: entry,
                builder: (_, __) => const SizedBox(
                    width: 300, height: 70, child: Text('Chat row')))),
        overrides: [
          gatewayProvider.overrideWithValue(gateway),
          chatNamesProvider.overrideWith(_Names.new),
        ]);
    final gesture = await tester.startGesture(
        tester.getCenter(find.text('Chat row')),
        kind: PointerDeviceKind.mouse,
        buttons: kSecondaryMouseButton);
    await gesture.up();
    await tester.pumpAndSettle();
    final button = tester.widget<MenuItemButton>(find.ancestor(
        of: find.text('Rename chat'), matching: find.byType(MenuItemButton)));
    expect(button.onPressed, isNull);
  });
}
