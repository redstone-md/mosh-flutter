import 'package:mosh/src/app/mosh_select.dart';

typedef AudioDeviceOption = ({String id, String label});

/// Whether the saved device is no longer among the [devices] the system
/// reports. The system default (a null [preferredId]) is never missing.
bool audioDeviceMissing(List<AudioDeviceOption> devices, String? preferredId) =>
    preferredId != null && !devices.any((device) => device.id == preferredId);

/// The choices of a device picker: the system default first, then a saved
/// device the system no longer reports (shown, but not choosable), then each
/// reported device.
List<MoshSelectOption<String?>> audioDeviceOptions(
  List<AudioDeviceOption> devices,
  String? preferredId, {
  required String defaultLabel,
  required String unavailableLabel,
}) =>
    [
      MoshSelectOption(null, defaultLabel),
      if (audioDeviceMissing(devices, preferredId))
        MoshSelectOption(preferredId, unavailableLabel, enabled: false),
      for (final device in devices) MoshSelectOption(device.id, device.label),
    ];
