import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/settings/settings_toggle_card.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

/// Detailed diagnostics: off by default; on, the field log records calls
/// and the network each second.
class DetailedDiagnosticsToggle extends ConsumerWidget {
  const DetailedDiagnosticsToggle({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context)!;
    final bridge = ref.watch(bridgeFacadeProvider);
    return SettingsToggleCard(
      key: const PageStorageKey('about-detailed-diagnostics-details'),
      icon: MoshIcons.chart,
      title: l.detailedDiagnosticsTitle,
      subtitle: l.detailedDiagnosticsSubtitle,
      detailsTitle: l.detailedDiagnosticsDetailsTitle,
      details: l.detailedDiagnosticsDetails,
      read: bridge.detailedDiagnostics,
      write: (enabled) => bridge.setDetailedDiagnostics(enabled: enabled),
    );
  }
}
