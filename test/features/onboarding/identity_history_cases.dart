import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/onboarding/identity_history.dart';
import 'package:mosh/src/rust/device_link/types.dart';

import '../../support/scriptable_device_link.dart';

void main() {
  test('a fresh installation', () {
    expect(hasIdentityHistory(setupDeviceSnapshot()), isFalse);
  });

  test('an identity that can no longer join another user', () {
    expect(hasIdentityHistory(setupDeviceSnapshot(canJoin: false)), isTrue);
  });

  test('a removed device', () {
    expect(hasIdentityHistory(setupDeviceSnapshot(revoked: true)), isTrue);
  });

  test('a user with a second device', () {
    expect(hasIdentityHistory(setupDeviceSnapshot(devices: 2)), isTrue);
  });

  test('a link in progress', () {
    final snapshot = setupDeviceSnapshot(
        phase: DeviceLinkPhase.awaitingConfirmation,
        role: DeviceLinkRole.joining);
    expect(hasIdentityHistory(snapshot), isTrue);
  });

  test('a linked device', () {
    final snapshot = setupDeviceSnapshot(phase: DeviceLinkPhase.linked);
    expect(hasIdentityHistory(snapshot), isTrue);
  });
}
