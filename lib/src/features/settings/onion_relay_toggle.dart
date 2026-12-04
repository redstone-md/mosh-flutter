import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

import 'settings_card.dart';
import 'settings_toggle_card.dart';

/// The desktop's consent to relay other people's onion traffic, under the
/// card above it. Phones never relay, so they show nothing.
class OnionRelayToggle extends ConsumerWidget {
  const OnionRelayToggle({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final platform = Theme.of(context).platform;
    if (platform == TargetPlatform.android || platform == TargetPlatform.iOS) {
      return const SizedBox.shrink();
    }
    final l = AppLocalizations.of(context)!;
    final bridge = ref.read(bridgeFacadeProvider);
    return Padding(
      padding: const EdgeInsets.only(top: SettingsSurface.gap),
      child: SettingsToggleCard(
        key: const PageStorageKey('connection-onion-relay-details'),
        icon: MoshIcons.connection,
        title: l.settingsOnionRelayTitle,
        subtitle: l.settingsOnionRelaySubtitle,
        detailsTitle: l.settingsOnionRelayDetailsTitle,
        details: l.settingsOnionRelayDetails,
        read: bridge.onionRelayEnabled,
        write: (enabled) => bridge.setOnionRelayEnabled(enabled: enabled),
      ),
    );
  }
}
