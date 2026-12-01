// Pure cases for lib/src/features/vpn/vpn_consent_error.dart: what the VPN
// consent modal says when accepting failed. Run from network_choice_test.dart.
import 'package:flutter/widgets.dart' show Locale;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/vpn/network_choice_provider.dart';
import 'package:mosh/src/features/vpn/vpn_consent_error.dart';

final _l = lookupAppLocalizations(const Locale('en'));

void main() {
  group('vpnConsentErrorText', () {
    test('a failed restart', () {
      const error =
          NetworkChoiceError(NetworkChoiceFailure.restart, 'relaunch refused');
      expect(vpnConsentErrorText(error, _l),
          'Saved, but Mosh could not restart. Close it completely and open it again.');
    });

    test('a failed restart whose cause is an exception', () {
      final error =
          NetworkChoiceError(NetworkChoiceFailure.restart, Exception('boom'));
      expect(vpnConsentErrorText(error, _l),
          'Saved, but Mosh could not restart. Close it completely and open it again.');
    });

    test('a failed save whose cause is an exception', () {
      final error =
          NetworkChoiceError(NetworkChoiceFailure.save, Exception('boom'));
      expect(vpnConsentErrorText(error, _l), 'Exception: boom');
    });

    test('a failed save whose cause is an error', () {
      final error =
          NetworkChoiceError(NetworkChoiceFailure.save, StateError('busy'));
      expect(vpnConsentErrorText(error, _l), 'Could not save your answer');
    });

    test('a failure that is not a network choice error', () {
      expect(vpnConsentErrorText(Exception('boom'), _l),
          'Could not save your answer');
    });
  });
}
