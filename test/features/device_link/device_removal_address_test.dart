// Removing a device offers a reset of the contact address: the removed
// device keeps the address, so links already shared reach it until a reset
// (ADR 0056). The address is permanent, so nothing resets on its own.
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/device_link/device_link_provider.dart';
import 'package:mosh/src/features/device_link/devices_settings_section.dart';
import 'package:mosh/src/state/gateway_provider.dart';

import '../../support/pump.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_device_link.dart';

void main() {
  late ScriptableDeviceLink devices;
  late ScriptableBridge bridge;

  setUp(() {
    devices = ScriptableDeviceLink(
        snapshot: setupDeviceSnapshot(canJoin: false, devices: 2));
    bridge = ScriptableBridge();
  });

  Future<void> removeTheOtherDevice(WidgetTester tester) async {
    await pumpScreen(
        tester,
        const Scaffold(
            body: SingleChildScrollView(child: DevicesSettingsSection())),
        overrides: [
          deviceLinkCommandsProvider.overrideWithValue(devices),
          deviceLinkPollIntervalProvider.overrideWithValue(null),
          bridgeFacadeProvider.overrideWithValue(bridge),
        ]);
    await tester.tap(find.byTooltip('Remove device'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove device'));
    await tester.pumpAndSettle();
  }

  testWidgets('a removal offers the reset, and taking it resets the address',
      (tester) async {
    await removeTheOtherDevice(tester);

    expect(devices.argValues<String>(DeviceLinkMethod.revoke, 'deviceId'),
        ['device-1']);
    expect(find.text('Reset your contact address?'), findsOneWidget);
    await tester.tap(find.text('Reset'));
    await tester.pumpAndSettle();
    expect(bridge.countOf(BridgeMethod.resetContactAddress), 1);
  });

  testWidgets('declining the offer keeps the address', (tester) async {
    await removeTheOtherDevice(tester);

    await tester.tap(find.text('Not now'));
    await tester.pumpAndSettle();
    expect(find.text('Reset your contact address?'), findsNothing);
    expect(bridge.countOf(BridgeMethod.resetContactAddress), 0);
  });

  testWidgets('with no address there is nothing to offer', (tester) async {
    bridge.hasAddress = false;
    await removeTheOtherDevice(tester);

    expect(devices.countOf(DeviceLinkMethod.revoke), 1);
    expect(find.text('Reset your contact address?'), findsNothing);
  });

  testWidgets('a removal that failed offers nothing', (tester) async {
    devices.actionError = StateError('roster write failed');
    await removeTheOtherDevice(tester);

    expect(find.text('Reset your contact address?'), findsNothing);
    expect(bridge.countOf(BridgeMethod.hasContactAddress), 0);
  });
}
