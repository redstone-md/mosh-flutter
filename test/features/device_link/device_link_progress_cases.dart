import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/device_link/device_link_state.dart';
import 'package:mosh/src/rust/device_link/types.dart';

void main() {
  group('linkStep', () {
    for (final (phase, step) in [
      (DeviceLinkPhase.idle, 0),
      (DeviceLinkPhase.showingQr, 0),
      (DeviceLinkPhase.connecting, 0),
      (DeviceLinkPhase.awaitingApproval, 1),
      (DeviceLinkPhase.awaitingConfirmation, 1),
      (DeviceLinkPhase.delivering, 2),
      (DeviceLinkPhase.linked, 0),
      (DeviceLinkPhase.failed, 0),
    ]) {
      test('${phase.name} stands on step $step', () {
        expect(phase.linkStep, step);
      });
    }
  });
}
