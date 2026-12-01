import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/sessions/rail_item.dart';
import 'package:mosh/src/features/sessions/sessions_screen.dart';
import 'package:mosh/src/state/gateway_provider.dart';

import '../../support/message_builders.dart';
import '../../support/pump.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';

final dm =
    TestSnapshots.dm(sessionId: 'dm', peerDisplayName: 'Alice', messages: [
  TestMessages.dm(
      fromDevice: 'me', body: 'first\n  message', sentAtMs: BigInt.from(20)),
  TestMessages.dm(fromDevice: 'Alice', body: '', sentAtMs: BigInt.from(100)),
  TestMessages.dm(fromDevice: 'Alice', body: 'old', sentAtMs: BigInt.one),
]);
final channel = TestSnapshots.channel(
    name: 'general',
    deviceFingerprint: 'self',
    messages: [
      TestMessages.channel(
          fromDevice: 'Bob',
          fromFingerprint: 'bob',
          body: 'channel news',
          sentAtMs: BigInt.from(30)),
    ]);
final group = TestSnapshots.group(
    groupId: 'group',
    label: 'Crew',
    deviceFingerprint: 'self',
    messages: [
      TestMessages.group(
          fromDevice: 'Charlie',
          fromFingerprint: 'charlie',
          body: 'group news',
          sentAtMs: BigInt.from(10)),
    ]);

void main() {
  testWidgets('search and kind chips change the real unified rail',
      (tester) async {
    final gateway = ScriptableGateway()
      ..seedSessions([dm])
      ..seedChannels([channel])
      ..seedGroups([group]);
    await pumpScreen(tester, const SessionsScreen(), overrides: [
      gatewayProvider.overrideWithValue(gateway),
      bridgeFacadeProvider.overrideWithValue(
          ScriptableBridge(conversations: gateway.conversations)),
    ]);
    List<String> titles() => tester
        .widgetList<RailItem>(find.byType(RailItem))
        .map((r) => r.title)
        .toList();
    expect(titles(), ['#general', 'Alice', 'Crew']);
    expect(find.text('You: first message'), findsOneWidget);
    await tester.tap(find.widgetWithText(ChoiceChip, 'Groups'));
    await tester.pumpAndSettle();
    expect(titles(), ['Crew']);
    await tester.enterText(find.byKey(const Key('chat-list-search')), 'Bob');
    await tester.pumpAndSettle();
    expect(find.text('Nothing matches “Bob”'), findsOneWidget);
    expect(find.text('Search looks through chat names and messages'),
        findsOneWidget);
    await tester.tap(find.widgetWithText(ChoiceChip, 'All'));
    await tester.pumpAndSettle();
    expect(titles(), ['#general']);
  });
}
