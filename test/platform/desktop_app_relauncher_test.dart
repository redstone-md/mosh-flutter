import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/app/mosh_switch.dart';

import 'package:mosh/src/features/settings/connection_settings_section.dart';
import 'package:mosh/src/features/vpn/vpn_consent_overlay.dart';
import '../support/pump.dart';
import '../support/scriptable_bridge.dart';
import 'package:mosh/src/platform/desktop_app_relauncher.dart';
import 'package:mosh/src/rust/api/vpn.dart';
import 'package:mosh/src/rust/network_inventory.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

void main() {
  group('DesktopAppRelauncher', () {
    group('relaunch', () {
      test('on Windows: the same executable and arguments, then exit',
          () async {
        String? executable;
        List<String>? arguments;
        ProcessStartMode? mode;
        int? exitCode;
        final relauncher = DesktopAppRelauncher(
          executable: r'C:\Program Files\Mosh\mosh.exe',
          arguments: const ['mosh://invite?mesh=7x9v', '--profile', 'work'],
          isWindows: () => true,
          start: (path, args, startMode) async {
            executable = path;
            arguments = args;
            mode = startMode;
          },
          terminate: (code) => exitCode = code,
        );

        await relauncher.relaunch();

        expect(executable, r'C:\Program Files\Mosh\mosh.exe');
        expect(arguments, ['mosh://invite?mesh=7x9v', '--profile', 'work']);
        expect(mode, ProcessStartMode.detached);
        expect(exitCode, 0);
      });

      test('a spawn still starting: no exit yet', () async {
        final events = <String>[];
        final spawn = Completer<void>();
        final relauncher = DesktopAppRelauncher(
          executable: 'mosh',
          arguments: const [],
          isWindows: () => true,
          start: (_, __, ___) {
            events.add('spawn');
            return spawn.future;
          },
          terminate: (_) => events.add('terminate'),
        );

        final pending = relauncher.relaunch();
        expect(events, ['spawn']);

        spawn.complete();
        await pending;

        expect(events, ['spawn', 'terminate']);
      });

      test('a spawn that fails: the error, and no exit', () async {
        var terminateCount = 0;
        final relauncher = DesktopAppRelauncher(
          executable: 'mosh',
          arguments: const [],
          isWindows: () => true,
          start: (_, __, ___) async {
            throw StateError('spawn failed');
          },
          terminate: (_) => terminateCount++,
        );

        await expectLater(relauncher.relaunch(), throwsStateError);
        expect(terminateCount, 0);
      });

      test('off Windows: nothing', () async {
        var spawnCount = 0;
        var terminateCount = 0;
        final relauncher = DesktopAppRelauncher(
          executable: 'mosh',
          arguments: const [],
          isWindows: () => false,
          start: (_, __, ___) async => spawnCount++,
          terminate: (_) => terminateCount++,
        );

        await relauncher.relaunch();

        expect(spawnCount, 0);
        expect(terminateCount, 0);
      });
    });
  });

  group('production relaunch wiring', () {
    testWidgets('VPN consent overlay invokes the scoped relauncher',
        (tester) async {
      final bridge = ScriptableBridge()
        ..seedVpnDetection(_ownsDefault())
        ..seedInterfaces([_iface(name: 'eth0', ipv4: '192.168.1.5')]);
      final relauncher = _RecordingRelauncher();

      await pumpScreen(
          tester,
          DesktopAppRelauncherScope(
              relauncher: relauncher.value,
              child: VpnConsentOverlay(child: const SizedBox())),
          overrides: [bridgeFacadeProvider.overrideWithValue(bridge)]);

      await tester.tap(find.text('Route around the VPN'));
      // The button spins until the app is gone: nothing settles.
      await tester.pump();
      await tester.pump();

      expect(relauncher.events, ['spawn', 'terminate']);
    });

    testWidgets(
        'ConnectionSettingsSection passes the scoped relauncher to '
        'BindInterfaceField', (tester) async {
      final bridge = ScriptableBridge()
        ..seedInterfaces([_iface(name: 'eth0', ipv4: '192.168.1.5')]);
      final relauncher = _RecordingRelauncher();

      await pumpScreen(
          tester,
          DesktopAppRelauncherScope(
              relauncher: relauncher.value,
              child: Scaffold(
                body: SingleChildScrollView(
                  // The connection section is where the advanced controls
                  // live since the onboarding disclosure moved to the
                  // settings screen.
                  child: ConnectionSettingsSection(),
                ),
              )),
          overrides: [bridgeFacadeProvider.overrideWithValue(bridge)]);

      await tester.tap(find.text('Set up VPN bypass'));
      await tester.pumpAndSettle();
      final toggle = find.byType(MoshSwitchRow);
      await tester.ensureVisible(toggle);
      await tester.tap(toggle);
      await tester.pumpAndSettle();

      expect(relauncher.events, ['spawn', 'terminate']);
    });
  });
}

class _RecordingRelauncher {
  final events = <String>[];

  late final value = DesktopAppRelauncher(
    executable: 'mosh',
    arguments: const [],
    isWindows: () => true,
    start: (_, __, ___) async => events.add('spawn'),
    terminate: (_) => events.add('terminate'),
  );
}

NetworkInterfaceInfo _iface({required String name, required String ipv4}) =>
    NetworkInterfaceInfo(
      name: name,
      description: '',
      index: 0,
      ipv4: ipv4,
      isLoopback: false,
      isUp: true,
      isVirtual: false,
      isVpn: false,
      isDefaultRoute: false,
    );

VpnDetection _ownsDefault() => const VpnDetection(
      vpnLikely: true,
      suspectInterfaces: ['tun0'],
      vpnOwnsDefaultRoute: true,
    );
