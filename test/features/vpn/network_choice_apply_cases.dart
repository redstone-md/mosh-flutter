// How a saved network choice takes effect per host
// (lib/src/features/vpn/network_choice_apply.dart) and what the VPN prompt
// and the settings switch do on a host that applies it live (iOS).
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/app/mosh_select.dart';
import 'package:mosh/src/app/mosh_switch.dart';
import 'package:mosh/src/features/shared/toasts/toaster.dart';
import 'package:mosh/src/features/vpn/network_choice_provider.dart';
import 'package:mosh/src/features/vpn/vpn_bypass_blocked_announcer.dart';
import 'package:mosh/src/features/vpn/vpn_bypass_blocked_provider.dart';
import 'package:mosh/src/rust/vpn_consent.dart';
import 'package:mosh/src/features/vpn/bind_interface_field.dart';
import 'package:mosh/src/features/vpn/network_choice_apply.dart';
import 'package:mosh/src/features/vpn/vpn_consent_modal.dart';
import 'package:mosh/src/features/vpn/vpn_consent_overlay.dart';
import 'package:mosh/src/platform/desktop_app_relauncher.dart';
import 'package:mosh/src/rust/api/vpn.dart';
import 'package:mosh/src/rust/network_inventory.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;
import '../../support/pump.dart';
import '../../support/scriptable_bridge.dart';

const _title = "A VPN is carrying Mosh's traffic";

DesktopAppRelauncher _relauncher({required bool windows}) =>
    DesktopAppRelauncher(
      arguments: const [],
      executable: 'mosh',
      isWindows: () => windows,
      start: (_, __, ___) async {},
      terminate: (_) {},
    );

/// A host on Wi-Fi whose VPN owns the default route.
ScriptableBridge _wifiUnderVpn() => ScriptableBridge()
  ..seedVpnDetection(const VpnDetection(
    vpnLikely: true,
    suspectInterfaces: ['utun4'],
    vpnOwnsDefaultRoute: true,
  ))
  ..seedInterfaces(const [
    NetworkInterfaceInfo(
      name: 'en0',
      description: '',
      index: 14,
      ipv4: '192.168.1.23',
      isLoopback: false,
      isUp: true,
      isVirtual: false,
      isVpn: false,
      isDefaultRoute: false,
    ),
  ]);

Future<AppLocalizations> _l() =>
    AppLocalizations.delegate.load(const Locale('en'));

Future<void> _pumpOverlay(WidgetTester tester, ScriptableBridge bridge) =>
    pumpScreen(
        tester,
        DesktopAppRelauncherScope(
            relauncher: _relauncher(windows: false),
            child: VpnBypassBlockedAnnouncer(
                child: VpnConsentOverlay(child: const SizedBox()))),
        overrides: [bridgeFacadeProvider.overrideWithValue(bridge)]);

void main() {
  test('a host that relaunches itself applies by relaunch on any platform', () {
    for (final platform in TargetPlatform.values) {
      expect(
          NetworkChoiceApply.of(_relauncher(windows: true), platform: platform),
          NetworkChoiceApply.relaunch);
    }
  });

  test('only iOS applies live; every other host needs a manual restart', () {
    final relauncher = _relauncher(windows: false);
    for (final platform in TargetPlatform.values) {
      final apply = NetworkChoiceApply.of(relauncher, platform: platform);
      final ios = platform == TargetPlatform.iOS;
      expect(apply,
          ios ? NetworkChoiceApply.live : NetworkChoiceApply.manualRestart);
      expect(apply.isLive, ios);
      expect(apply.prompts, ios,
          reason: 'never ask where a yes would wait for a manual restart');
    }
    expect(NetworkChoiceApply.relaunch.prompts, isTrue);
  });

  testWidgets('an iPhone under a VPN is asked, and a yes needs no restart',
      (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    final bridge = _wifiUnderVpn();
    await _pumpOverlay(tester, bridge);

    expect(find.text(_title), findsOneWidget);
    expect(find.textContaining('applies right away'), findsOneWidget);
    expect(find.textContaining('Wi-Fi or mobile data'), findsOneWidget);
    expect(find.textContaining('en0'), findsNothing,
        reason: 'kernel interface names mean nothing to a phone owner');
    expect(find.textContaining('restarts'), findsNothing);

    await tester.tap(find.text('Route around the VPN'));
    await tester.pumpAndSettle();

    expect(
        bridge
            .lastCall(BridgeMethod.setVpnBypassConsent)
            ?.arg<String?>('interfaceName'),
        'en0');
    expect(find.text(_title), findsNothing,
        reason: 'the prompt must not wait for a relaunch that never comes');

    // Turning the bypass off in Settings clears the saved consent. The
    // question was answered this launch and must not come back.
    final container = ProviderScope.containerOf(
        tester.element(find.byType(VpnConsentOverlay)));
    await container.read(networkChoiceProvider(bridge).notifier).clear();
    await tester.pumpAndSettle();
    expect(find.text(_title), findsNothing);
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('a host that needs a manual restart is not interrupted',
      (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    final bridge = _wifiUnderVpn();
    await _pumpOverlay(tester, bridge);

    expect(find.text(_title), findsNothing);
    expect(bridge.countOf(BridgeMethod.setVpnBypassConsent), 0);
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('a failed save on a live host returns to the question',
      (tester) async {
    final bridge = _wifiUnderVpn()
      ..failAlways(BridgeMethod.setVpnBypassConsent, error: Exception('boom'));
    await pumpScreen(
      tester,
      Scaffold(
        body: VpnConsentModal(
          bridge: bridge,
          l: await _l(),
          onAccept: () async {},
          appliesLive: true,
        ),
      ),
    );

    await tester.tap(find.text('Route around the VPN'));
    await tester.pumpAndSettle();

    expect(find.text(_title), findsOneWidget);
    expect(find.text('Route around the VPN'), findsOneWidget);
  });

  testWidgets('the settings switch on a live host never asks for a restart',
      (tester) async {
    final bridge = _wifiUnderVpn();
    var restarts = 0;
    await pumpScreen(
      tester,
      Scaffold(
        body: BindInterfaceField(
          bridge: bridge,
          l: await _l(),
          onAccept: () async => restarts++,
          canRelaunch: false,
          appliesLive: true,
        ),
      ),
    );
    expect(find.textContaining('with no restart'), findsOneWidget);
    expect(find.textContaining('en0'), findsNothing);
    expect(find.byType(MoshSelect<String>), findsNothing,
        reason: 'the followed interface is not a pick');

    await tester.tap(find.byType(MoshSwitchRow));
    await tester.pumpAndSettle();

    expect(
        bridge
            .lastCall(BridgeMethod.setVpnBypassConsent)
            ?.arg<String?>('interfaceName'),
        'en0');
    expect(find.textContaining('with no restart'), findsOneWidget);
    expect(find.textContaining('Close Mosh completely'), findsNothing);
    expect(find.textContaining('close Mosh completely'), findsNothing);
  });

  group('a VPN that blocks the bypass', () {
    Future<void> pumpSettings(WidgetTester tester, ScriptableBridge bridge) =>
        pumpScreen(
          tester,
          Scaffold(
            body: BindInterfaceField(
                bridge: bridge,
                l: lookupAppLocalizations(const Locale('en')),
                onAccept: () async {}),
          ),
          overrides: [bridgeFacadeProvider.overrideWithValue(bridge)],
        );

    testWidgets('is explained under the switch, with both ways out',
        (tester) async {
      final bridge = _wifiUnderVpn()
        ..seedVpnConsent(const VpnBypassConsent(interface_: 'en0', index: 14))
        ..seedVpnBypassBlocked(true);
      await pumpSettings(tester, bridge);

      expect(find.text('Your VPN is blocking the bypass'), findsOneWidget);
      expect(find.textContaining('kill switch'), findsOneWidget);
    });

    testWidgets('is not claimed while the bypass is off', (tester) async {
      // Off: a stale verdict must not accuse a VPN nobody is going around.
      final off = _wifiUnderVpn()..seedVpnBypassBlocked(true);
      await pumpSettings(tester, off);
      expect(find.text('Your VPN is blocking the bypass'), findsNothing);
    });

    testWidgets('a working bypass shows no warning', (tester) async {
      final working = _wifiUnderVpn()
        ..seedVpnConsent(const VpnBypassConsent(interface_: 'en0', index: 14));
      await pumpSettings(tester, working);
      expect(find.text('Your VPN is blocking the bypass'), findsNothing);
    });

    testWidgets('an unreadable verdict is not a warning', (tester) async {
      final bridge = _wifiUnderVpn()
        ..seedVpnConsent(const VpnBypassConsent(interface_: 'en0', index: 14))
        ..seedVpnBypassBlocked(true)
        ..failAlways(BridgeMethod.vpnBypassBlocked, error: Exception('boom'));
      await pumpSettings(tester, bridge);
      expect(find.text('Your VPN is blocking the bypass'), findsNothing);
    });

    testWidgets('is announced once when it starts, and again after it clears',
        (tester) async {
      final bridge = _wifiUnderVpn()
        ..seedVpnConsent(const VpnBypassConsent(interface_: 'en0', index: 14));
      await _pumpOverlay(tester, bridge);
      final container = ProviderScope.containerOf(
          tester.element(find.byType(VpnConsentOverlay)));
      final blocked = container.read(vpnBypassBlockedProvider.notifier);
      final toaster = container.read(toasterProvider);
      int toasts() => toaster.toasts
          .where((toast) => toast.message.contains('your VPN is blocking it'))
          .length;

      await blocked.refresh();
      await tester.pump();
      expect(toasts(), 0);

      bridge.seedVpnBypassBlocked(true);
      await blocked.refresh();
      await blocked.refresh();
      await tester.pump();
      expect(toasts(), 1);
      expect(toaster.toasts.single.kind, ToastKind.error);

      toaster.dismiss(toaster.toasts.single.id);
      bridge.seedVpnBypassBlocked(false);
      await blocked.refresh();
      bridge.seedVpnBypassBlocked(true);
      await blocked.refresh();
      await tester.pump();
      expect(toasts(), 1, reason: 'a new block is a new event');

      // A read that fails mid-block is not the block ending.
      toaster.dismiss(toaster.toasts.single.id);
      bridge.failAlways(BridgeMethod.vpnBypassBlocked,
          error: Exception('boom'));
      await blocked.refresh();
      await tester.pump();
      expect(container.read(vpnBypassBlockedProvider), isTrue);
      expect(toasts(), 0);
      await tester.pumpAndSettle();
    });
  });
}
