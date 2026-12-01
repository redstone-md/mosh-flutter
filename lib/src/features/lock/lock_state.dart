import 'package:flutter/services.dart' show PlatformException;

/// Visual state of the lock screen: `authenticating` is the spinner while
/// a retry is in flight; `canceled` is the rest state after a biometric
/// cancel; `failed` is the belt-and-braces state for a
/// authentication or DEK error that slipped past `main()`'s gate
/// (rare -- such errors would normally crash `main()`); `insecureDevice`
/// is the NOT-recoverable `BIOMETRIC_UNAVAILABLE` state (no enrolled
/// device credential) -- see `MoshLockScreen.initialState`.
enum LockState {
  authenticating,
  canceled,
  failed,
  insecureDevice;

  static const _cancellations = {
    'cancel',
    'canceled',
    'cancelled',
    'AUTHENTICATION_CANCELED',
    'AUTHENTICATION_CANCELLED',
  };

  /// The state an unlock that threw [error] leaves the screen in.
  /// Cancellation remains retryable; unavailable auth or persistence
  /// shows the failure without opening protected content. Any error that
  /// is not a [PlatformException] (a future caller, a flaky Keystore) is
  /// a failure too, shown rather than blanking.
  static LockState afterFailure(Object error) {
    if (error is! PlatformException) return LockState.failed;
    final insecure = error.code == 'BIOMETRIC_UNAVAILABLE' ||
        (error.message?.contains('BIOMETRIC_UNAVAILABLE') ?? false);
    if (insecure) return LockState.insecureDevice;
    return _cancellations.contains(error.code)
        ? LockState.canceled
        : LockState.failed;
  }
}
