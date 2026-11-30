import 'package:mosh/src/rust/device_link/types.dart';

enum DeviceLinkExit {
  ready,
  linkApproved,
  blocked;

  /// Where cancelling a link leaves setup, from the snapshots before and
  /// after the cancel: a link still delivering or under way blocks it, one
  /// approved in the meantime asks for a deliberate continuation, and
  /// anything else is ready.
  static DeviceLinkExit afterCancel(
      DeviceLinkSnapshot before, DeviceLinkSnapshot after) {
    if (after.phase == DeviceLinkPhase.delivering ||
        after.role != null && after.phase != DeviceLinkPhase.linked) {
      return DeviceLinkExit.blocked;
    }
    if (after.devices.length > before.devices.length ||
        before.canJoin && !after.canJoin) {
      return DeviceLinkExit.linkApproved;
    }
    return DeviceLinkExit.ready;
  }
}

extension DeviceLinkProgress on DeviceLinkPhase {
  /// Which of a link's three steps this phase stands on, from 0: showing or
  /// reading the QR, approving, then finishing.
  int get linkStep => switch (this) {
        DeviceLinkPhase.awaitingApproval ||
        DeviceLinkPhase.awaitingConfirmation =>
          1,
        DeviceLinkPhase.delivering => 2,
        _ => 0,
      };
}

/// Native proof plus the lifetime of a Flutter action using that proof.
class DeviceLinkState {
  const DeviceLinkState(
      {required this.snapshot,
      this.busy = false,
      this.actionError,
      this.readError});

  final DeviceLinkSnapshot snapshot;
  final bool busy;
  final Object? actionError;
  final Object? readError;

  Object? get error => actionError ?? readError;

  bool get delivering => snapshot.phase == DeviceLinkPhase.delivering;
  bool get pending => snapshot.role != null && !idle;
  bool get connected =>
      snapshot.phase == DeviceLinkPhase.linked || snapshot.devices.length > 1;
  bool get idle =>
      snapshot.phase == DeviceLinkPhase.idle ||
      snapshot.phase == DeviceLinkPhase.failed ||
      snapshot.phase == DeviceLinkPhase.linked;

  DeviceLinkState copyWith({
    DeviceLinkSnapshot? snapshot,
    bool? busy,
    Object? actionError,
    Object? readError,
    bool clearError = false,
    bool clearReadError = false,
  }) =>
      DeviceLinkState(
          snapshot: snapshot ?? this.snapshot,
          busy: busy ?? this.busy,
          actionError: clearError ? null : actionError ?? this.actionError,
          readError: clearReadError ? null : readError ?? this.readError);
}
