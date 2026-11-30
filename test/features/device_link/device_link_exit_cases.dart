import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/device_link/device_link_state.dart';
import 'package:mosh/src/rust/device_link/types.dart';

import '../../support/scriptable_device_link.dart';

void main() {
  group('afterCancel', () {
    final joining = setupDeviceSnapshot(
        phase: DeviceLinkPhase.awaitingConfirmation,
        role: DeviceLinkRole.joining);

    test('a link that went back to idle', () {
      expect(DeviceLinkExit.afterCancel(joining, setupDeviceSnapshot()),
          DeviceLinkExit.ready);
    });

    test('a link still delivering', () {
      final after = setupDeviceSnapshot(phase: DeviceLinkPhase.delivering);
      expect(
          DeviceLinkExit.afterCancel(joining, after), DeviceLinkExit.blocked);
    });

    test('a link still under way', () {
      final after = setupDeviceSnapshot(
          phase: DeviceLinkPhase.awaitingConfirmation,
          role: DeviceLinkRole.joining);
      expect(
          DeviceLinkExit.afterCancel(joining, after), DeviceLinkExit.blocked);
    });

    test('a link that finished', () {
      final after = setupDeviceSnapshot(
          phase: DeviceLinkPhase.linked, role: DeviceLinkRole.joining);
      expect(DeviceLinkExit.afterCancel(joining, after), DeviceLinkExit.ready);
    });

    test('a device added in the meantime', () {
      final after = setupDeviceSnapshot(devices: 2);
      expect(DeviceLinkExit.afterCancel(joining, after),
          DeviceLinkExit.linkApproved);
    });

    test('an identity that joined another user in the meantime', () {
      final after = setupDeviceSnapshot(canJoin: false);
      expect(DeviceLinkExit.afterCancel(joining, after),
          DeviceLinkExit.linkApproved);
    });

    test('an identity that could not join before', () {
      final before = setupDeviceSnapshot(canJoin: false);
      final after = setupDeviceSnapshot(canJoin: false);
      expect(DeviceLinkExit.afterCancel(before, after), DeviceLinkExit.ready);
    });
  });
}
