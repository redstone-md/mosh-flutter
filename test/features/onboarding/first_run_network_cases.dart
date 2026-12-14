import 'dart:async';

import 'package:flutter/foundation.dart';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/onboarding/first_run_profile.dart';
import 'package:mosh/src/features/sessions/sessions_screen.dart';
import 'package:mosh/src/platform/desktop_app_relauncher.dart';
import 'package:mosh/src/rust/api/vpn.dart';
import 'package:mosh/src/rust/network_inventory.dart';
import 'package:mosh/src/rust/vpn_consent.dart';

import '../../support/first_run.dart';
import '../../support/first_run_preview.dart';
import '../../support/scriptable_bridge.dart';

const _ethernet = NetworkInterfaceInfo(
    name: 'Ethernet',
    description: '',
    index: 1,
    ipv4: '192.168.1.5',
    isUp: true,
    isLoopback: false,
    isVirtual: false,
    isVpn: false,
    isDefaultRoute: true);

FirstRunHarness _harness() => FirstRunHarness(
    profile:
        const FirstRunProfile(displayName: 'Juno', step: SetupStep.network),
    bridge: ScriptableBridge()..seedInterfaces([_ethernet]));

Future<void> _chooseEthernet(WidgetTester tester) async {
  await tapSetup(tester, 'Automatic, system connection');
  await tapSetup(tester, 'Ethernet - 192.168.1.5');
}

void main() {
  testWidgets('Windows saves completion before starting the replacement',
      (tester) async {
    final harness = _harness();
    final events = <String>[];
    final relauncher = DesktopAppRelauncher(
        arguments: const [],
        executable: 'mosh.exe',
        isWindows: () => true,
        start: (executable, _, __) async {
          expect(harness.store.profile!.completed, isTrue);
          expect(executable, 'mosh.exe');
          events.add('start');
        },
        terminate: (_) => events.add('exit'));
    await harness.pump(tester, relauncher: relauncher);
    await _chooseEthernet(tester);
    expect(find.textContaining('outside your VPN'), findsOneWidget);
    await tapSetup(tester, 'Save and restart');
    expect(
        harness.bridge
            .lastCall(BridgeMethod.setVpnBypassConsent)!
            .arg<String>('interfaceName'),
        'Ethernet');
    expect(events, ['start', 'exit']);
  });

  for (final stage in ['consent', 'completion']) {
    testWidgets('closing during $stage save still completes and restarts',
        (tester) async {
      final harness = _harness();
      final completion = Completer<void>();
      final events = <String>[];
      final relauncher = DesktopAppRelauncher(
          arguments: const [],
          isWindows: () => true,
          start: (_, __, ___) async {
            expect(harness.store.profile!.completed, isTrue);
            events.add('start');
          },
          terminate: (_) => events.add('exit'));
      await harness.pump(tester, relauncher: relauncher);
      await _chooseEthernet(tester);
      if (stage == 'consent') {
        harness.bridge.hold(BridgeMethod.setVpnBypassConsent);
      } else {
        harness.store.completionWrite = completion.future;
      }
      await tapSetup(tester, 'Save and restart');
      expect(harness.store.profile!.completed, isFalse);
      await tester.pumpWidget(const SizedBox.shrink());
      if (stage == 'consent') {
        harness.bridge.release(BridgeMethod.setVpnBypassConsent);
      } else {
        completion.complete();
      }
      await tester.pumpAndSettle();
      expect(harness.store.profile!.completed, isTrue);
      expect(events, ['start', 'exit']);
      expect(harness.bridge.countOf(BridgeMethod.setVpnBypassConsent), 1);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('failed bypass write keeps setup open and can retry',
      (tester) async {
    final harness = _harness()
      ..bridge.failNext(BridgeMethod.setVpnBypassConsent);
    await harness.pump(tester);
    await _chooseEthernet(tester);
    await tapSetup(tester, 'Save and finish');
    expect(find.textContaining('Could not save'), findsOneWidget);
    expect(harness.store.profile!.completed, isFalse);
    await tapSetup(tester, 'Save and finish');
    expect(find.text('Restart Mosh to apply the connection'), findsOneWidget);
    expect(harness.store.profile!.completed, isTrue);
    expect(find.byType(SessionsScreen), findsNothing);
    await tapSetup(tester, 'Understood');
    expect(harness.store.profile!.completed, isTrue);
    expect(find.byType(SessionsScreen), findsOneWidget);
  });

  testWidgets('restart failure retains the saved choice and enables retry',
      (tester) async {
    final harness = _harness();
    var fail = true;
    final relauncher = DesktopAppRelauncher(
        arguments: const [],
        executable: 'mosh.exe',
        isWindows: () => true,
        start: (_, __, ___) async {
          if (fail) throw StateError('restart');
        },
        terminate: (_) {});
    await harness.pump(tester, relauncher: relauncher);
    await _chooseEthernet(tester);
    await tapSetup(tester, 'Save and restart');
    expect(find.textContaining('could not restart'), findsOneWidget);
    expect(harness.store.profile!.completed, isTrue);
    expect(find.byType(SessionsScreen), findsNothing);
    fail = false;
    await tapSetup(tester, 'Save and restart');
    expect(find.byType(SessionsScreen), findsOneWidget);
  });

  testWidgets('network read failure recovers without changing consent',
      (tester) async {
    final harness = _harness()..bridge.failNext(BridgeMethod.listInterfaces);
    await harness.pump(tester);
    expect(find.text('Could not read network state'), findsOneWidget);
    await tapSetup(tester, 'Retry');
    expect(find.text('Automatic, system connection'), findsOneWidget);
    expect(harness.bridge.countOf(BridgeMethod.setVpnBypassConsent), 0);
    await tapSetup(tester, 'Save and finish');
    expect(harness.bridge.countOf(BridgeMethod.setVpnBypassConsent), 0);
    expect(find.byType(SessionsScreen), findsOneWidget);
  });

  testWidgets('resizing preserves the selected adapter and bypass explanation',
      (tester) async {
    await prepareSetupPreview(tester);
    final harness = _harness();
    await harness.pump(tester);
    await _chooseEthernet(tester);
    tester.view.physicalSize = const Size(320, 568);
    await tester.pumpAndSettle();
    expect(find.text('Ethernet - 192.168.1.5'), findsOneWidget);
    expect(find.textContaining('outside your VPN'), findsOneWidget);
    await saveSetupPreview(tester, 'first-run-network-bypass-small');
    await tester.ensureVisible(find.text('Save and finish'));
    expect(tester.takeException(), isNull);
    tester.view.physicalSize = const Size(1280, 680);
    await tester.pumpAndSettle();
    await tapSetup(tester, 'Save and finish');
    expect(
        harness.bridge
            .lastCall(BridgeMethod.setVpnBypassConsent)!
            .arg<String>('interfaceName'),
        'Ethernet');
    await tapSetup(tester, 'Understood');
    expect(harness.store.profile!.completed, isTrue);
  });

  testWidgets('unavailable saved adapter must be replaced before finishing',
      (tester) async {
    final harness = _harness()
      ..bridge.seedVpnConsent(
          const VpnBypassConsent(interface_: 'Missing', index: 2));
    await harness.pump(tester);
    expect(find.text('Missing (unavailable)'), findsOneWidget);
    expect(
        tester
            .widget<FilledButton>(
                find.widgetWithText(FilledButton, 'Save and finish'))
            .onPressed,
        isNull);
    await tapSetup(tester, 'Missing (unavailable)');
    await tapSetup(tester, 'Automatic, system connection');
    await tapSetup(tester, 'Save and finish');
    await tapSetup(tester, 'Understood');
    expect(
        harness.bridge
            .lastCall(BridgeMethod.setVpnBypassConsent)!
            .arg<String?>('interfaceName'),
        isNull);
  });

  testWidgets('Back and Continue keep the unsaved adapter selection',
      (tester) async {
    final harness = _harness();
    await harness.pump(tester);
    await _chooseEthernet(tester);
    await tapSetup(tester, 'Back');
    await tapSetup(tester, 'This is my first device');
    expect(find.text('Ethernet - 192.168.1.5'), findsOneWidget);
    expect(find.textContaining('outside your VPN'), findsOneWidget);
    expect(harness.bridge.countOf(BridgeMethod.setVpnBypassConsent), 0);
    expect(harness.bridge.countOf(BridgeMethod.listInterfaces), 1);
  });

  testWidgets('detected VPN is explained without silently enabling bypass',
      (tester) async {
    final harness = _harness()
      ..bridge.seedVpnDetection(const VpnDetection(
          vpnLikely: true,
          suspectInterfaces: ['Tunnel'],
          vpnOwnsDefaultRoute: true));
    await harness.pump(tester);
    expect(find.text('Your VPN currently carries the default network route.'),
        findsOneWidget);
    await tapSetup(tester, 'Save and finish');
    expect(harness.bridge.countOf(BridgeMethod.setVpnBypassConsent), 0);
    expect(find.text('Route around the VPN'), findsNothing);
  });

  // An iPhone follows whichever radio is up and ignores a named adapter
  // (mosh-core/src/vpn_follow.rs), so setup offers the bypass itself, not a
  // list of adapters that would be saved and never honoured.
  testWidgets('an iPhone is offered the bypass, not adapters it would ignore',
      (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    final harness = FirstRunHarness(
        profile:
            const FirstRunProfile(displayName: 'Juno', step: SetupStep.network),
        bridge: ScriptableBridge()
          ..seedInterfaces([
            _phoneLink('en0', '192.168.1.23'),
            _phoneLink('pdp_ip0', '10.20.30.40'),
          ]));
    await harness.pump(tester);
    expect(find.textContaining('physical network interface'), findsNothing);

    await tapSetup(tester, 'Automatic, system connection');
    expect(find.textContaining('en0'), findsNothing);
    expect(find.textContaining('pdp_ip0'), findsNothing);
    await tapSetup(tester, 'Go around the VPN');
    expect(find.textContaining('Wi-Fi or mobile data'), findsOneWidget);
    expect(find.textContaining('this interface'), findsNothing);

    await tapSetup(tester, 'Save and finish');
    expect(harness.bridge.countOf(BridgeMethod.setVpnBypassConsent), 1);
    expect(find.text('Restart Mosh to apply the connection'), findsNothing);
    expect(find.byType(SessionsScreen), findsOneWidget);
    debugDefaultTargetPlatformOverride = null;
  });
}

NetworkInterfaceInfo _phoneLink(String name, String ipv4) =>
    NetworkInterfaceInfo(
        name: name,
        description: '',
        index: 1,
        ipv4: ipv4,
        isUp: true,
        isLoopback: false,
        isVirtual: false,
        isVpn: false,
        isDefaultRoute: false);
