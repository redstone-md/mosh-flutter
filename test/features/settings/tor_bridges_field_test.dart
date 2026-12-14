import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/app/mosh_theme.dart';
import 'package:mosh/src/features/settings/tor_bridges_field.dart';
import 'package:mosh/src/state/gateway_provider.dart';

import '../../support/pump.dart';
import '../../support/scriptable_bridge.dart';

const _obfs4 =
    'obfs4 192.0.2.55:38114 316E643333645F6D79216558614D3931657A5F5F';
const _webtunnel = 'webtunnel [2001:db8::1]:443 url=https://bridge.example/x';

Future<void> _pump(WidgetTester tester, ScriptableBridge bridge) async {
  final container = ProviderContainer(
    overrides: [bridgeFacadeProvider.overrideWithValue(bridge)],
    retry: (_, __) => null,
  );
  addTearDown(container.dispose);
  await pumpScreen(
      tester,
      Theme(
        data: buildMoshTheme(),
        child: const Scaffold(
            body: SingleChildScrollView(
                padding: EdgeInsets.all(16), child: TorBridgesField())),
      ),
      container: container);
}

String _field(WidgetTester tester) =>
    tester.widget<TextField>(find.byType(TextField)).controller!.text;

void main() {
  testWidgets('pasted lines are saved and named as what Tor enters through',
      (tester) async {
    final bridge = ScriptableBridge();
    await _pump(tester, bridge);
    expect(find.textContaining('No bridges are saved'), findsOneWidget);
    expect(find.text('Remove bridges'), findsNothing);

    await tester.enterText(find.byType(TextField), '$_obfs4\n\n$_webtunnel\n');
    await tester.tap(find.text('Save bridges'));
    await tester.pumpAndSettle();

    expect(bridge.lastCall(BridgeMethod.setTorBridges)?.arg<String>('pasted'),
        '$_obfs4\n\n$_webtunnel\n');
    expect(find.textContaining('2 bridges saved'), findsOneWidget);
    expect(_field(tester), '$_obfs4\n$_webtunnel');
  });

  testWidgets('saved bridges are shown and can be removed', (tester) async {
    final bridge = ScriptableBridge()..seedTorBridges([_obfs4]);
    await _pump(tester, bridge);
    expect(_field(tester), _obfs4);
    expect(find.textContaining('1 bridge saved'), findsOneWidget);

    await tester.tap(find.text('Remove bridges'));
    await tester.pumpAndSettle();

    expect(
        bridge.lastCall(BridgeMethod.setTorBridges)?.arg<String>('pasted'), '');
    expect(find.textContaining('No bridges are saved'), findsOneWidget);
    expect(_field(tester), isEmpty);
  });

  testWidgets('a refused line is named and what was typed stays',
      (tester) async {
    final bridge = ScriptableBridge()..seedTorBridges([_obfs4]);
    await _pump(tester, bridge);
    bridge.failNext(BridgeMethod.setTorBridges,
        error: 'line 2: snowflake bridges are not supported');

    await tester.enterText(find.byType(TextField), '$_obfs4\nsnowflake x');
    await tester.tap(find.text('Save bridges'));
    await tester.pumpAndSettle();

    expect(
        find.text('Line 2 cannot be used: snowflake bridges are not supported'),
        findsOneWidget);
    expect(_field(tester), '$_obfs4\nsnowflake x');
    expect(find.text('Remove bridges'), findsOneWidget);
  });

  testWidgets('bridges that cannot be read say so', (tester) async {
    final bridge = ScriptableBridge()
      ..failNext(BridgeMethod.torBridges,
          error: 'the saved bridges cannot be read');
    await _pump(tester, bridge);
    expect(
        find.text('Bridges were not saved: the saved bridges cannot be read'),
        findsOneWidget);
  });
}
