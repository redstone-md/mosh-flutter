// Pure tests for how About names the installed build
// (lib/src/features/settings/installed_version.dart), with the real English
// localizations.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations_en.dart';
import 'package:mosh/src/features/settings/installed_version.dart';
import 'package:package_info_plus/package_info_plus.dart';

final _l = AppLocalizationsEn();

AsyncValue<PackageInfo> _read(
        {String version = '9.8.7-dev', String build = '42'}) =>
    AsyncValue.data(PackageInfo(
      appName: 'Mosh',
      packageName: 'dev.mosh',
      version: version,
      buildNumber: build,
    ));

final _failed = AsyncValue<PackageInfo>.error(
    StateError('package unavailable'), StackTrace.empty);

void main() {
  group('installedVersionLabel', () {
    test('a version with its build', () {
      expect(installedVersionLabel(_l, _read()), 'Version 9.8.7-dev, build 42');
    });

    test('a version with no build', () {
      expect(installedVersionLabel(_l, _read(build: '')), 'Version 9.8.7-dev');
    });

    test('a read that names no version', () {
      expect(
          installedVersionLabel(_l, _read(version: '')), 'Version unavailable');
    });

    test('a read still on its way', () {
      expect(installedVersionLabel(_l, const AsyncValue.loading()),
          'Reading version…');
    });

    test('a failed read', () {
      expect(installedVersionLabel(_l, _failed), 'Version unavailable');
    });
  });

  group('hasInstalledVersion', () {
    test('a read that names a version', () {
      expect(hasInstalledVersion(_read()), true);
    });

    test('a read that names no version', () {
      expect(hasInstalledVersion(_read(version: '')), false);
    });

    test('a read still on its way', () {
      expect(hasInstalledVersion(const AsyncValue.loading()), false);
    });

    test('a failed read', () {
      expect(hasInstalledVersion(_failed), false);
    });
  });
}
