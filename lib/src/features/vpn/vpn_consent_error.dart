import 'package:mosh/l10n/app_localizations.dart';

import 'network_choice_provider.dart';

/// What the VPN consent modal says when accepting failed: a restart that
/// failed after the answer was saved asks for a manual one, and anything
/// else gets a generic line. The cause itself goes to the log, not the UI.
String vpnConsentErrorText(Object error, AppLocalizations l) =>
    error is NetworkChoiceError && error.kind == NetworkChoiceFailure.restart
        ? l.bindAdapterRestartError
        : l.vpnConsentErrorFallback;
