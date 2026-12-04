import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport/tor/status.dart';
import 'package:mosh/src/state/anonymity_providers.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

import 'settings_toggle_card.dart';

/// "Always anonymous" (MOSH-175): every chat through Tor, trusted contacts
/// too. Tor's own state stays in view under it, since every anonymous chat
/// waits on it.
class AlwaysAnonymousToggle extends ConsumerWidget {
  const AlwaysAnonymousToggle({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context)!;
    final bridge = ref.watch(bridgeFacadeProvider);
    final tor = ref.watch(torStatusProvider).value;
    // The screen may be gone by the time the switch is saved.
    final container = ProviderScope.containerOf(context, listen: false);
    return SettingsToggleCard(
      key: const PageStorageKey('privacy-always-anonymous-details'),
      detailsTitle: l.settingsAlwaysAnonymousDetailsTitle,
      details: l.settingsAlwaysAnonymousDetails,
      icon: MoshIcons.shield,
      title: l.settingsAlwaysAnonymousTitle,
      subtitle: l.settingsAlwaysAnonymousSubtitle,
      notice: tor == null ? null : _torNotice(l, tor),
      read: bridge.alwaysAnonymous,
      write: (enabled) async {
        await bridge.setAlwaysAnonymous(enabled: enabled);
        container.invalidate(alwaysAnonymousProvider);
      },
    );
  }
}

String? _torNotice(AppLocalizations l, TorStatus tor) => switch (tor) {
      TorStatus(phase: TorPhase.running || TorPhase.idle) => null,
      TorStatus(phase: TorPhase.starting) => l.torStarting,
      TorStatus(phase: TorPhase.failed, failure: final reason?) =>
        l.torFailed(reason),
      TorStatus(phase: TorPhase.failed) => l.dmTorFailed,
    };
