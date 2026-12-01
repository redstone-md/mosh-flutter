import 'package:mosh/l10n/app_localizations.dart';

import 'network_choice_provider.dart';

/// What the VPN consent modal says when accepting failed: a restart that
/// failed after the answer was saved asks for a manual one, a save that
/// failed with an exception shows that exception's text, and anything else
/// gets a generic line.
String vpnConsentErrorText(Object error, AppLocalizations l) =>
    error is NetworkChoiceError && error.kind == NetworkChoiceFailure.restart
        ? l.bindAdapterRestartError
        : error is NetworkChoiceError && error.cause is Exception
            ? error.cause.toString()
            : l.vpnConsentErrorFallback;
