import 'package:mosh/src/features/device_link/device_link_state.dart';

/// The one way on from the setup device step.
enum SetupDeviceAction {
  /// A link waits for its answer: giving it up is the way on.
  cancelLink,

  /// Nothing linked: this device starts its own profile.
  firstDevice,

  /// A link has connected this device: carry on with it.
  continueOn,
}

/// What the setup device step offers under its link card.
typedef SetupDeviceControls = ({
  SetupDeviceAction action,
  bool actionEnabled,
  bool backEnabled,
});

/// The step's controls for the link's state, null while it loads or after it
/// failed to load. A busy, delivering or unreadable link locks both ways out,
/// and a pending one also keeps Back off.
SetupDeviceControls setupDeviceControls(DeviceLinkState? link) {
  final pending = link?.pending ?? false;
  final connected = link?.connected ?? false;
  final locked =
      link == null || link.busy || link.delivering || link.readError != null;
  return (
    action: pending && !connected
        ? SetupDeviceAction.cancelLink
        : connected
            ? SetupDeviceAction.continueOn
            : SetupDeviceAction.firstDevice,
    actionEnabled: !locked,
    backEnabled: !(locked || pending),
  );
}
