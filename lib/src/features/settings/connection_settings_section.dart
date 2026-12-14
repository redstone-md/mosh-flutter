import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/vpn/bind_interface_field.dart';
import 'package:mosh/src/features/vpn/network_choice_apply.dart';
import 'package:mosh/src/platform/desktop_app_relauncher.dart';
import 'package:mosh/src/state/gateway_provider.dart';

import 'onion_relay_toggle.dart';
import 'settings_disclosure.dart';
import 'tor_bridges_field.dart';
import 'package:mosh/src/features/background/android_waiting_settings.dart';

/// Optional adapter override for networks where VPN interferes with
/// discovery, and the desktop's consent to relay onion traffic.
class ConnectionSettingsSection extends ConsumerWidget {
  const ConnectionSettingsSection({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context)!;
    final relauncher = DesktopAppRelauncherScope.of(context);
    final live = NetworkChoiceApply.of(relauncher).isLive;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      const AndroidWaitingSettings(),
      SettingsDisclosure(
        key: const PageStorageKey('connection-vpn'),
        icon: MoshIcons.network,
        title: l.settingsVpnTitle,
        summary: live ? l.settingsVpnSummaryLive : l.settingsVpnSummary,
        label: l.settingsVpnSetup,
        child: BindInterfaceField(
          bridge: ref.watch(bridgeFacadeProvider),
          l: l,
          onAccept: relauncher.relaunch,
          canRelaunch: relauncher.supported,
          appliesLive: live,
        ),
      ),
      SettingsDisclosure(
        key: const PageStorageKey('connection-tor-bridges'),
        icon: MoshIcons.shield,
        title: l.torBridgesTitle,
        summary: l.torBridgesSummary,
        label: l.torBridgesSetup,
        child: const TorBridgesField(),
      ),
      const OnionRelayToggle(),
    ]);
  }
}
