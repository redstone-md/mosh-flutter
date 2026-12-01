import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:package_info_plus/package_info_plus.dart';

/// Whether the package read named the installed version. The update notice
/// compares against it, so it waits for a successful read instead of
/// guessing.
bool hasInstalledVersion(AsyncValue<PackageInfo> info) =>
    info.value?.version.isNotEmpty ?? false;

/// The installed version as About names it: with its build number when the
/// platform has one, and unavailable rather than an invented build when the
/// read failed or named no version.
String installedVersionLabel(
        AppLocalizations l, AsyncValue<PackageInfo> info) =>
    info.when(
      data: (package) => package.version.isEmpty
          ? l.settingsAboutVersionUnavailable
          : package.buildNumber.isEmpty
              ? l.settingsAboutVersion(package.version)
              : l.settingsAboutVersionBuild(
                  package.version, package.buildNumber),
      loading: () => l.settingsAboutVersionLoading,
      error: (error, stack) => l.settingsAboutVersionUnavailable,
    );
