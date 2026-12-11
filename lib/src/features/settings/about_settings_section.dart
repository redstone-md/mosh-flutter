import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:package_info_plus/package_info_plus.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/distribution_channel_provider.dart';
import 'package:mosh/src/features/diagnostics/detailed_diagnostics_toggle.dart';
import 'package:mosh/src/features/diagnostics/field_log_actions.dart';

import 'about_update_notice.dart';
import 'app_package_info_provider.dart';
import 'installed_version.dart';
import 'settings_card.dart';

/// Build identity and protection limits, rather than runtime security status.
///
/// Only a build that updates itself checks the release feed: a store build
/// shows its version and leaves updates to the store that installed it.
/// Every build opens the license page, which `main` extends with the licenses
/// Flutter does not collect (`bundled_licenses.dart`).
class AboutSettingsSection extends ConsumerWidget {
  const AboutSettingsSection({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context)!;
    final text = Theme.of(context).textTheme;
    final info = ref.watch(appPackageInfoProvider);
    final selfUpdates = ref.watch(distributionChannelProvider).selfUpdates;
    return SettingsSurface(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _identity(context, l, info),
          if (selfUpdates && hasInstalledVersion(info)) ...[
            const SizedBox(height: 12),
            const AboutUpdateNotice(),
          ],
          const SizedBox(height: 20),
          Text(l.cryptoNoticeBody, style: text.bodySmall),
          const SizedBox(height: 12),
          Text(l.settingsAboutNetworkBody, style: text.bodySmall),
          const SizedBox(height: 8),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              // The page takes the app's name from MaterialApp's title.
              onPressed: () => showLicensePage(
                context: context,
                applicationVersion: info.value?.version,
              ),
              child: Text(l.settingsAboutLicenses),
            ),
          ),
          const SizedBox(height: SettingsSurface.gap),
          const DetailedDiagnosticsToggle(),
          const SizedBox(height: 8),
          const Align(
            alignment: AlignmentDirectional.centerStart,
            child: FieldLogActions(),
          ),
        ],
      ),
    );
  }

  Widget _identity(
      BuildContext context, AppLocalizations l, AsyncValue<PackageInfo> info) {
    return SettingsCardHeader(
        icon: MoshIcons.shield,
        title: 'Mosh',
        subtitle: installedVersionLabel(l, info));
  }
}
