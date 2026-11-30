// Where the rename rules reach the screen: the chat row's menu and the
// rename dialog. The rules' own cases are in chat_rename_rules_cases.dart;
// the rename journeys are in test/chat_rename_menu_test.dart.
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/chat_row_menu.dart';
import 'package:mosh/src/features/conversation/rename_chat_dialog.dart';
import 'package:mosh/src/features/sessions/rail_entry.dart';
import 'package:mosh/src/gateway/conversation_target.dart';

import '../../support/message_builders.dart';
import '../../support/pump.dart';

void main() {
  group('ChatRowMenu', () {
    testWidgets('a group member right-clicks a group row', (tester) async {
      final entry = GroupRailEntry(TestSnapshots.group(
          groupId: 'group',
          deviceFingerprint: 'fp-me',
          messages: const [],
          isAdmin: false));
      await pumpScreen(
          tester,
          Scaffold(
              body: ChatRowMenu(
                  entry: entry,
                  builder: (_, __) => const SizedBox(
                      width: 300, height: 70, child: Text('Chat row')))));

      final gesture = await tester.startGesture(
          tester.getCenter(find.text('Chat row')),
          kind: PointerDeviceKind.mouse,
          buttons: kSecondaryMouseButton);
      await gesture.up();
      await tester.pumpAndSettle();

      expect(find.text('Rename chat'), findsNothing);
    });
  });

  group('RenameChatDialog', () {
    testWidgets('a private chat that has no personal name', (tester) async {
      await pumpScreen(
          tester,
          const Scaffold(
              body: RenameChatDialog(
                  target: DmTarget('session'),
                  initialName: 'Alice',
                  originalName: 'Alice')));

      expect(find.text('Reset name'), findsNothing);
    });
  });
}
