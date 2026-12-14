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

Future<void> _pump(WidgetTester tester, ScriptableBridge bridge,
    {bool settle = true}) async {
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
      container: container,
      settle: settle);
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

  // Regression: the answer of a read or a save wrote the saved lines over
  // whatever had been typed while it was under way.
  testWidgets('the lines cannot be edited while a read or a save is under way',
      (tester) async {
    final bridge = ScriptableBridge()..seedTorBridges([_obfs4]);
    bridge.hold(BridgeMethod.torBridges);
    await _pump(tester, bridge, settle: false);
    expect(tester.widget<TextField>(find.byType(TextField)).enabled, isFalse);

    bridge.release(BridgeMethod.torBridges);
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(find.byType(TextField)).enabled, isTrue);

    bridge.hold(BridgeMethod.setTorBridges);
    await tester.tap(find.text('Save bridges'));
    await tester.pump();
    expect(tester.widget<TextField>(find.byType(TextField)).enabled, isFalse);
    bridge.release(BridgeMethod.setTorBridges);
    await tester.pumpAndSettle();
    expect(_field(tester), _obfs4);
  });

  testWidgets('what is saved is announced when it changes', (tester) async {
    final handle = tester.ensureSemantics();
    await _pump(tester, ScriptableBridge()..seedTorBridges([_obfs4]));
    final status = tester.getSemantics(find.textContaining('1 bridge saved'));
    expect(status.flagsCollection.isLiveRegion, isTrue);
    handle.dispose();
  });

  testWidgets('the help names the transports this build takes', (tester) async {
    await _pump(tester, ScriptableBridge());

    expect(find.textContaining('these bridges: obfs4, webtunnel.'),
        findsOneWidget);
  });

  // Snowflake is a library that not every build carries.
  testWidgets('a build with Snowflake names it in the help', (tester) async {
    await _pump(
        tester,
        ScriptableBridge()
          ..seedTorBridgeTransports(['obfs4', 'webtunnel', 'snowflake']));

    expect(find.textContaining('these bridges: obfs4, webtunnel, snowflake.'),
        findsOneWidget);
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
