// Pure tests for the progress of a running update download
// (UpdateInstallDownloading in lib/src/features/settings/app_update_install.dart).
import 'package:flutter/widgets.dart' show Locale;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/settings/about_update_notice.dart';
import 'package:mosh/src/features/settings/app_update_install.dart';

void main() {
  group('UpdateInstallDownloading', () {
    group('fraction', () {
      test('half of a declared size', () {
        const download = UpdateInstallDownloading(received: 512, total: 1024);
        expect(download.fraction, 0.5);
      });

      test('all of a declared size', () {
        const download = UpdateInstallDownloading(received: 1024, total: 1024);
        expect(download.fraction, 1.0);
      });

      test('no declared size', () {
        const download = UpdateInstallDownloading(received: 512);
        expect(download.fraction, null);
      });

      test('a declared size of zero', () {
        const download = UpdateInstallDownloading(received: 512, total: 0);
        expect(download.fraction, null);
      });
    });

    group('percent', () {
      test('half of a declared size', () {
        const download = UpdateInstallDownloading(received: 512, total: 1024);
        expect(download.percent, 50);
      });

      test('a third, rounded down', () {
        const download = UpdateInstallDownloading(received: 1, total: 3);
        expect(download.percent, 33);
      });

      test('two thirds, rounded up', () {
        const download = UpdateInstallDownloading(received: 2, total: 3);
        expect(download.percent, 67);
      });

      test('no declared size', () {
        const download = UpdateInstallDownloading(received: 512);
        expect(download.percent, 0);
      });
    });
  });

  group('updateDownloadingText', () {
    final l = lookupAppLocalizations(const Locale('en'));

    test('half of a declared size', () {
      const download = UpdateInstallDownloading(received: 512, total: 1024);
      expect(updateDownloadingText(l, download), 'Downloading the update… 50%');
    });

    test('no declared size', () {
      const download = UpdateInstallDownloading(received: 512);
      expect(updateDownloadingText(l, download), 'Downloading the update…');
    });
  });
}
