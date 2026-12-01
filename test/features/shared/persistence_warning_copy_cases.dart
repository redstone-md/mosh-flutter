import 'package:flutter/widgets.dart' show Locale;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/shared/persistence_warning_copy.dart';
import 'package:mosh/src/state/persistence_warning_provider.dart';

final _l = lookupAppLocalizations(const Locale('en'));

void main() {
  group('persistenceWarningCopy', () {
    test('history unavailable, with a reason', () {
      const warning = PersistenceWarning(
          kind: PersistenceWarningKind.unavailable, reason: 'no instance');
      expect(persistenceWarningCopy(warning, _l), (
        'History is not being saved',
        'You can keep messaging, but messages may be lost after restarting '
            'the app. Reason: no instance',
      ));
    });

    test('history unavailable, without a reason', () {
      const warning =
          PersistenceWarning(kind: PersistenceWarningKind.unavailable);
      expect(persistenceWarningCopy(warning, _l), (
        'History is not being saved',
        'You can keep messaging, but messages may be lost after restarting '
            'the app.',
      ));
    });

    test('a status that could not be read', () {
      const warning = PersistenceWarning(
          kind: PersistenceWarningKind.error, reason: 'gateway exploded');
      expect(persistenceWarningCopy(warning, _l), (
        'History status unavailable',
        'Mosh could not confirm encrypted local history status. '
            'Reason: gateway exploded',
      ));
    });

    // The provider always gives a failed read its error, so this body is
    // not reached today.
    test(
        'a status that could not be read, without a reason (today: "Reason: ")',
        () {
      const warning = PersistenceWarning(kind: PersistenceWarningKind.error);
      expect(persistenceWarningCopy(warning, _l), (
        'History status unavailable',
        'Mosh could not confirm encrypted local history status. Reason: ',
      ));
    });
  });
}
