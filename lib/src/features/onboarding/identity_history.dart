import 'package:mosh/src/rust/device_link/types.dart';

/// Whether this installation's identity was already used: it cannot join
/// another user, was removed, has other devices, is in the middle of linking
/// or is linked. Such an installation skips setup.
bool hasIdentityHistory(DeviceLinkSnapshot snapshot) =>
    !snapshot.canJoin ||
    snapshot.revoked ||
    snapshot.devices.length > 1 ||
    snapshot.role != null ||
    snapshot.phase == DeviceLinkPhase.linked;
