import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport/tor/status.dart';

/// What keeps an anonymous group or organisation off Tor right now
/// (MOSH-175): Tor still starting, or failed while messages wait. Null
/// while it runs, before anything asked for it, or before [tor], what
/// `torStatusProvider` read, has its first answer.
String? torTrouble(AppLocalizations l, TorStatus? tor) => switch (tor?.phase) {
      TorPhase.starting => l.transportTorStarting,
      TorPhase.failed => l.dmTorFailed,
      _ => null,
    };
