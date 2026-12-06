// The group header's invitation menu, and the Tor state an anonymous
// group's line reads. Real clipboard channel calls are observed below. The
// rest of the line under the name is `group_header_line_cases.dart`.
import 'package:flutter/services.dart' show SystemChannels, LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter/material.dart' show AppBar;
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/conversation/group_screen.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport/tor/status.dart';
import 'package:mosh/src/rust/private_group_runtime.dart' show GroupSnapshot;
import 'package:mosh/src/state/channel_group_providers.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

import '../../support/message_builders.dart';
import '../../support/pump.dart';
import '../../support/scriptable_bridge.dart';

Future<void> _pumpGroup(WidgetTester tester, GroupSnapshot snapshot,
        {ScriptableBridge? bridge}) =>
    pumpScreen(tester, GroupScreen(groupId: snapshot.groupId), overrides: [
      groupSnapshotProvider(snapshot.groupId)
          .overrideWith((ref) async => snapshot),
      if (bridge != null) bridgeFacadeProvider.overrideWithValue(bridge),
    ]);

Future<void> _openMenu(WidgetTester tester) async {
  await tester.tap(find.byTooltip('More chat actions'));
  await tester.pumpAndSettle();
}

GroupSnapshot _snapshot(
        {bool admin = false, String? invite, bool anonymous = false}) =>
    TestSnapshots.group(
        groupId: 'header-group',
        deviceFingerprint: 'fp-me',
        messages: [],
        label: 'Design team',
        isAdmin: admin,
        state: 'Active',
        inviteUri: invite,
        anonymous: anonymous);

void main() {
  testWidgets('copy invitation writes the URI and acknowledges it in the menu',
      (tester) async {
    const uri = 'mosh://invite?mesh=m&session=g#fp=Y';
    String? copied;
    tester.binding.defaultBinaryMessenger
        .setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') {
        copied = (call.arguments as Map)['text'] as String;
      }
      return null;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger
        .setMockMethodCallHandler(SystemChannels.platform, null));
    await _pumpGroup(tester, _snapshot(invite: uri));
    await _openMenu(tester);
    expect(find.byIcon(MoshIcons.copy), findsOneWidget);
    await tester.tap(find.text('Copy invite'));
    await tester.pumpAndSettle();
    expect(copied, uri);
    await _openMenu(tester);
    expect(find.text('Invite copied'), findsOneWidget);
    expect(find.byIcon(MoshIcons.check), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 1600));
    await tester.pumpAndSettle();
    // A popup is a snapshot of its entries; reopen to read the reverted state.
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await _openMenu(tester);
    expect(find.text('Copy invite'), findsOneWidget);
    expect(find.text('Invite copied'), findsNothing);
  });

  testWidgets('absent invitation exposes no copy action', (tester) async {
    await _pumpGroup(tester, _snapshot(admin: true));
    await _openMenu(tester);
    expect(find.text('Copy invite'), findsNothing);
    expect(find.text('Invite copied'), findsNothing);
  });

  testWidgets('an anonymous group says Tor did not start', (tester) async {
    final bridge = ScriptableBridge()
      ..seedTorStatus(
          const TorStatus(phase: TorPhase.failed, failure: 'no network'));
    await _pumpGroup(tester, _snapshot(anonymous: true), bridge: bridge);
    expect(
        find.descendant(
            of: find.byType(AppBar),
            matching:
                find.textContaining('Tor did not start, messages are waiting')),
        findsOneWidget);
    expect(find.textContaining('through Tor'), findsNothing);
  });
}
