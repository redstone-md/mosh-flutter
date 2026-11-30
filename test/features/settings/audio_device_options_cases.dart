// Pure cases for lib/src/features/settings/audio_device_options.dart: which
// choices a device picker offers. Run from voice_settings_section_test.dart.
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/app/mosh_select.dart';
import 'package:mosh/src/features/settings/audio_device_options.dart';

const _usb = (id: 'usb', label: 'USB microphone');
const _headset = (id: 'headset', label: 'Headset microphone');

/// `MoshSelectOption` has no value equality; compare what a picker shows.
List<(String?, String, bool)> _shown(List<MoshSelectOption<String?>> options) =>
    [for (final o in options) (o.value, o.label, o.enabled)];

List<(String?, String, bool)> _options(
        List<AudioDeviceOption> devices, String? preferredId) =>
    _shown(audioDeviceOptions(devices, preferredId,
        defaultLabel: 'System default', unavailableLabel: 'Unavailable'));

void main() {
  group('audioDeviceMissing', () {
    test('the system default', () {
      expect(audioDeviceMissing([_usb], null), isFalse);
    });

    test('a saved device the system reports', () {
      expect(audioDeviceMissing([_usb, _headset], 'headset'), isFalse);
    });

    test('a saved device the system no longer reports', () {
      expect(audioDeviceMissing([_usb], 'headset'), isTrue);
    });

    test('a saved device while the system reports none', () {
      expect(audioDeviceMissing([], 'headset'), isTrue);
    });
  });

  group('audioDeviceOptions', () {
    test('the system default saved', () {
      expect(_options([_usb, _headset], null), [
        (null, 'System default', true),
        ('usb', 'USB microphone', true),
        ('headset', 'Headset microphone', true),
      ]);
    });

    test('a saved device the system reports', () {
      expect(_options([_usb, _headset], 'usb'), [
        (null, 'System default', true),
        ('usb', 'USB microphone', true),
        ('headset', 'Headset microphone', true),
      ]);
    });

    test('a saved device the system no longer reports', () {
      expect(_options([_usb], 'headset'), [
        (null, 'System default', true),
        ('headset', 'Unavailable', false),
        ('usb', 'USB microphone', true),
      ]);
    });

    test('no devices reported', () {
      expect(_options([], null), [(null, 'System default', true)]);
    });
  });
}
