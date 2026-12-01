import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/state/persistence_warning_provider.dart';

/// The localized title and body of the Storage banner for [warning].
(String, String) persistenceWarningCopy(
    PersistenceWarning warning, AppLocalizations l) {
  final reason = warning.reason;
  // Both bodies take the reason as ` <persistenceWarningReason>` (leading
  // space), or nothing when there is none.
  final suffix = reason == null ? '' : ' ${l.persistenceWarningReason(reason)}';
  return switch (warning.kind) {
    PersistenceWarningKind.unavailable => (
        l.persistenceWarningUnavailableTitle,
        l.persistenceWarningUnavailableBody(suffix),
      ),
    PersistenceWarningKind.error => (
        l.persistenceWarningErrorTitle,
        l.persistenceWarningErrorBody(suffix),
      ),
  };
}
