import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/device_link/device_link_state.dart';
import 'package:mosh/src/features/onboarding/setup_device_controls.dart';
import 'package:mosh/src/rust/device_link/types.dart';

import '../../support/scriptable_device_link.dart';

DeviceLinkState _link(DeviceLinkSnapshot snapshot,
        {bool busy = false, Object? readError}) =>
    DeviceLinkState(snapshot: snapshot, busy: busy, readError: readError);

DeviceLinkSnapshot _joining(DeviceLinkPhase phase, {int devices = 1}) =>
    setupDeviceSnapshot(
        role: DeviceLinkRole.joining, phase: phase, devices: devices);

void main() {
  test('a link still loading', () {
    expect(setupDeviceControls(null), (
      action: SetupDeviceAction.firstDevice,
      actionEnabled: false,
      backEnabled: false,
    ));
  });

  test('a fresh identity', () {
    expect(setupDeviceControls(_link(setupDeviceSnapshot())), (
      action: SetupDeviceAction.firstDevice,
      actionEnabled: true,
      backEnabled: true,
    ));
  });

  test('a link command in flight', () {
    expect(setupDeviceControls(_link(setupDeviceSnapshot(), busy: true)), (
      action: SetupDeviceAction.firstDevice,
      actionEnabled: false,
      backEnabled: false,
    ));
  });

  test('a link that could not be read again', () {
    final link = _link(setupDeviceSnapshot(), readError: StateError('read'));
    expect(setupDeviceControls(link), (
      action: SetupDeviceAction.firstDevice,
      actionEnabled: false,
      backEnabled: false,
    ));
  });

  test('a link awaiting confirmation', () {
    final link = _link(_joining(DeviceLinkPhase.awaitingConfirmation));
    expect(setupDeviceControls(link), (
      action: SetupDeviceAction.cancelLink,
      actionEnabled: true,
      backEnabled: false,
    ));
  });

  test('a link delivering', () {
    final link = _link(_joining(DeviceLinkPhase.delivering));
    expect(setupDeviceControls(link), (
      action: SetupDeviceAction.cancelLink,
      actionEnabled: false,
      backEnabled: false,
    ));
  });

  test('a link that failed', () {
    final link = _link(_joining(DeviceLinkPhase.failed));
    expect(setupDeviceControls(link), (
      action: SetupDeviceAction.firstDevice,
      actionEnabled: true,
      backEnabled: true,
    ));
  });

  test('a linked device', () {
    final link = _link(setupDeviceSnapshot(
        phase: DeviceLinkPhase.linked, canJoin: false, devices: 2));
    expect(setupDeviceControls(link), (
      action: SetupDeviceAction.continueOn,
      actionEnabled: true,
      backEnabled: true,
    ));
  });

  test('a second device listed while the link is still pending', () {
    final link =
        _link(_joining(DeviceLinkPhase.awaitingConfirmation, devices: 2));
    expect(setupDeviceControls(link), (
      action: SetupDeviceAction.continueOn,
      actionEnabled: true,
      backEnabled: false,
    ));
  });
}
