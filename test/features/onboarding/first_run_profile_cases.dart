import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/onboarding/first_run_profile.dart';

/// A profile's fields, compared whole.
(String, SetupStep, bool) _fields(FirstRunProfile profile) =>
    (profile.displayName, profile.step, profile.completed);

String _record(String name, String step, Object completed, {int version = 1}) =>
    '{"version":$version,"displayName":"$name","step":"$step",'
    '"completed":$completed}';

void main() {
  group('encode', () {
    test('a completed profile', () {
      const profile = FirstRunProfile(
          displayName: 'Juno', step: SetupStep.network, completed: true);
      expect(profile.encode(), _record('Juno', 'network', true));
    });
  });

  group('decode', () {
    test('a draft on the device step', () {
      final profile = FirstRunProfile.decode(_record('Juno', 'device', false));
      expect(_fields(profile), ('Juno', SetupStep.device, false));
    });

    test('a name with spaces around it', () {
      final profile =
          FirstRunProfile.decode(_record(' Juno ', 'device', false));
      expect(_fields(profile), ('Juno', SetupStep.device, false));
    });

    test('a fresh installation with no name yet', () {
      final profile = FirstRunProfile.decode(_record('', 'name', false));
      expect(_fields(profile), ('', SetupStep.name, false));
    });

    test('a completed installation with no name', () {
      final profile = FirstRunProfile.decode(_record('', 'network', true));
      expect(_fields(profile), ('', SetupStep.network, true));
    });

    test('a blank name past the name step', () {
      expect(() => FirstRunProfile.decode(_record(' ', 'network', false)),
          throwsFormatException);
    });

    test('a name of 64 characters', () {
      final profile =
          FirstRunProfile.decode(_record('a' * 64, 'device', false));
      expect(_fields(profile), ('a' * 64, SetupStep.device, false));
    });

    test('a name of 65 characters', () {
      expect(() => FirstRunProfile.decode(_record('a' * 65, 'device', false)),
          throwsFormatException);
    });

    test('a name of 64 emoji', () {
      final profile =
          FirstRunProfile.decode(_record('😀' * 64, 'device', false));
      expect(_fields(profile), ('😀' * 64, SetupStep.device, false));
    });

    test('a name of 65 emoji', () {
      expect(() => FirstRunProfile.decode(_record('😀' * 65, 'device', false)),
          throwsFormatException);
    });

    test('an unknown step', () {
      expect(() => FirstRunProfile.decode(_record('Juno', 'welcome', false)),
          throwsFormatException);
    });

    test('a later version', () {
      expect(
          () => FirstRunProfile.decode(
              _record('Juno', 'name', false, version: 2)),
          throwsFormatException);
    });

    test('a completion that is not a bool', () {
      expect(() => FirstRunProfile.decode(_record('Juno', 'name', '"yes"')),
          throwsFormatException);
    });

    test('an empty object', () {
      expect(() => FirstRunProfile.decode('{}'), throwsFormatException);
    });

    test('text that is not JSON', () {
      expect(() => FirstRunProfile.decode('invalid'), throwsFormatException);
    });
  });
}
