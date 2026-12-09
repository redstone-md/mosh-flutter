import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

import 'settings_toggle_card.dart';

/// The maximum mode of anonymous calls (MOSH-179): three Moss relays of
/// different operators, Mosh's counted per server (MOSH-193), instead of two.
class MaxCallsToggle extends ConsumerWidget {
  const MaxCallsToggle({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context)!;
    final bridge = ref.watch(bridgeFacadeProvider);
    return SettingsToggleCard(
      key: const PageStorageKey('privacy-max-calls-details'),
      detailsTitle: l.settingsMaxCallsDetailsTitle,
      details: l.settingsMaxCallsDetails,
      icon: MoshIcons.call,
      title: l.settingsMaxCallsTitle,
      subtitle: l.settingsMaxCallsSubtitle,
      read: bridge.maxAnonymousCalls,
      write: (enabled) => bridge.setMaxAnonymousCalls(enabled: enabled),
    );
  }
}
