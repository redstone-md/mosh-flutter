import 'package:flutter/services.dart' show PlatformException;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/lock/lock_state.dart';

void main() {
  group('afterFailure', () {
    for (final code in [
      'cancel',
      'canceled',
      'cancelled',
      'AUTHENTICATION_CANCELED',
      'AUTHENTICATION_CANCELLED',
    ]) {
      test('a $code cancel', () {
        expect(LockState.afterFailure(PlatformException(code: code)),
            LockState.canceled);
      });
    }

    test('a device without a credential', () {
      final error = PlatformException(code: 'BIOMETRIC_UNAVAILABLE');
      expect(LockState.afterFailure(error), LockState.insecureDevice);
    });

    test('a device without a credential named only in the message', () {
      final error = PlatformException(
          code: 'DEK_INIT_FAILED', message: 'BIOMETRIC_UNAVAILABLE: no lock');
      expect(LockState.afterFailure(error), LockState.insecureDevice);
    });

    for (final code in [
      'DEK_STORAGE_UNAVAILABLE',
      'DEK_ENVELOPE_INVALID',
      'UNKNOWN_FAILURE',
    ]) {
      test('a $code failure', () {
        expect(LockState.afterFailure(PlatformException(code: code)),
            LockState.failed);
      });
    }

    test('an error from outside the platform', () {
      expect(LockState.afterFailure(StateError('keystore')), LockState.failed);
    });
  });
}
