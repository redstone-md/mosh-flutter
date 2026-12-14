import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/app/mosh_switch.dart';
import 'package:mosh/src/app/mosh_theme.dart';
import 'package:mosh/src/features/settings/connection_settings_section.dart';
import 'package:mosh/src/features/settings/onion_relay_toggle.dart';
import 'package:mosh/src/rust/network_inventory.dart';
import 'package:mosh/src/state/gateway_provider.dart';

import '../../support/pump.dart';
import '../../support/scriptable_bridge.dart';

Future<void> _pump(WidgetTester tester, ScriptableBridge bridge,
    {double textScale = 1, bool settle = true}) async {
  final container = ProviderContainer(
    overrides: [bridgeFacadeProvider.overrideWithValue(bridge)],
    retry: (_, __) => null,
  );
  addTearDown(container.dispose);
  await pumpScreen(
      tester,
      Theme(
        data: buildMoshTheme(),
        child: Builder(
            builder: (context) => MediaQuery(
                  data: MediaQuery.of(context)
                      .copyWith(textScaler: TextScaler.linear(textScale)),
                  child: Scaffold(
                      body: SingleChildScrollView(
                          padding: const EdgeInsets.all(16),
                          child: const ConnectionSettingsSection())),
                )),
      ),
      container: container,
      settle: settle);
}

Future<void> _open(WidgetTester tester, String label) async {
  await tester.ensureVisible(find.text(label));
  await tester.tap(find.text(label));
  await tester.pumpAndSettle();
}

ScriptableBridge _bridge() => ScriptableBridge()
  ..seedInterfaces([
    const NetworkInterfaceInfo(
        name: 'Ethernet',
        description: '',
        index: 1,
        ipv4: '192.168.1.5',
        isUp: true,
        isLoopback: false,
        isVirtual: false,
        isVpn: false,
        isDefaultRoute: true)
  ]);

const _relayTitle = 'Relay traffic for others';

void main() {
  testWidgets('a desktop offers relaying, off until the owner turns it on',
      (tester) async {
    final bridge = _bridge();
    await _pump(tester, bridge);
    final relaySwitch = find.descendant(
        of: find.byType(OnionRelayToggle), matching: find.byType(MoshSwitch));
    expect(find.text(_relayTitle), findsOneWidget);
    expect(tester.widget<MoshSwitch>(relaySwitch).value, isFalse);

    await tester.ensureVisible(relaySwitch);
    await tester.tap(relaySwitch);
    await tester.pumpAndSettle();
    expect(
        bridge
            .lastCall(BridgeMethod.setOnionRelayEnabled)
            ?.arg<bool>('enabled'),
        isTrue);
    expect(tester.widget<MoshSwitch>(relaySwitch).value, isTrue);
  }, variant: TargetPlatformVariant.desktop());

  testWidgets('a phone has no relaying setting', (tester) async {
    final bridge = _bridge();
    await _pump(tester, bridge);
    expect(find.text(_relayTitle), findsNothing);
    expect(bridge.countOf(BridgeMethod.onionRelayEnabled), 0);
  },
      variant:
          TargetPlatformVariant({TargetPlatform.android, TargetPlatform.iOS}));

  testWidgets('VPN interfaces load only when their controls are opened',
      (tester) async {
    final bridge = _bridge();
    await _pump(tester, bridge);
    expect(bridge.countOf(BridgeMethod.listInterfaces), 0);
    expect(bridge.countOf(BridgeMethod.nativeRuntimeStatus), 0);
    expect(bridge.countOf(BridgeMethod.mossLibraryInfo), 0);
    await _open(tester, 'Set up VPN bypass');
    expect(bridge.countOf(BridgeMethod.listInterfaces), 1);
    expect(find.text('VPN bypass'), findsOneWidget);
    expect(bridge.countOf(BridgeMethod.nativeRuntimeStatus), 0);
  });

  testWidgets('Tor bridges are read only when their controls are opened',
      (tester) async {
    final bridge = _bridge()..seedTorBridges(['obfs4 192.0.2.55:38114']);
    await _pump(tester, bridge);
    expect(find.text('Tor bridges (beta)'), findsOneWidget);
    expect(bridge.countOf(BridgeMethod.torBridges), 0);
    await _open(tester, 'Set up bridges');
    expect(bridge.countOf(BridgeMethod.torBridges), 1);
    expect(find.textContaining('1 bridge saved'), findsOneWidget);
  });

  testWidgets(
      'unsupported relaunch saves and shows manual restart after collapse',
      (tester) async {
    final bridge = _bridge();
    await _pump(tester, bridge);
    await _open(tester, 'Set up VPN bypass');
    expect(find.textContaining('After saving, close Mosh completely'),
        findsOneWidget);
    await tester.ensureVisible(find.byType(MoshSwitchRow));
    await tester.tap(find.byType(MoshSwitchRow));
    await tester.pumpAndSettle();
    expect(
        bridge
            .lastCall(BridgeMethod.setVpnBypassConsent)
            ?.arg<String?>('interfaceName'),
        'Ethernet');
    expect(find.textContaining('Saved. Close Mosh completely'), findsOneWidget);
    await _open(tester, 'Set up VPN bypass');
    await _open(tester, 'Set up VPN bypass');
    expect(find.textContaining('Saved. Close Mosh completely'), findsOneWidget);
    expect(bridge.countOf(BridgeMethod.listInterfaces), 1);
  });

  testWidgets('320px with enlarged text keeps the expanded VPN controls usable',
      (tester) async {
    tester.view.physicalSize = const Size(320, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final bridge = _bridge();
    await _pump(tester, bridge, textScale: 2);
    await _open(tester, 'Set up VPN bypass');
    await tester.ensureVisible(find.byTooltip('Refresh devices'));
    expect(find.text('VPN bypass'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
