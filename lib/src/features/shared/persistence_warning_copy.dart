import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/state/persistence_warning_provider.dart';

/// The localized title and body of the Storage banner for [warning].
(String, String) persistenceWarningCopy(
    PersistenceWarning warning, AppLocalizations l) {
  final reason = warning.reason;
  return switch (warning.kind) {
    // The persistence error is appended as ` <persistenceWarningReason>`
    // (leading space); the gateway-error body embeds its own `Reason:`.
    PersistenceWarningKind.unavailable => (
        l.persistenceWarningUnavailableTitle,
        l.persistenceWarningUnavailableBody(
            reason == null ? '' : ' ${l.persistenceWarningReason(reason)}'),
      ),
    PersistenceWarningKind.error => (
        l.persistenceWarningErrorTitle,
        l.persistenceWarningErrorBody(reason ?? ''),
      ),
  };
}
