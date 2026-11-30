import 'package:flutter/material.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_theme.dart';
import 'package:mosh/src/features/shared/mosh_progress_bar.dart';
import 'package:mosh/src/features/shared/toasts/toaster.dart';
import 'package:url_launcher/url_launcher.dart';

import 'app_release_provider.dart';
import 'app_update_install.dart';

/// Opens a page outside the app. Injectable, so a widget test records the
/// attempt instead of calling a platform plugin.
typedef ReleasePageOpener = Future<bool> Function(Uri page);

final releasePageOpenerProvider = Provider<ReleasePageOpener>(
  (_) => (page) => launchUrl(page, mode: LaunchMode.externalApplication),
);

/// Says whether the installed build is current and, when it is not, updates it.
///
/// Mosh downloads the release artifact, checks it against the published
/// checksum and hands it to the installer, which starts the new build; the app
/// never installs anything it cannot verify. Where this host has no artifact to
/// install — Linux, or a release published without installers — the notice
/// offers the release page instead of a button that cannot finish.
class AboutUpdateNotice extends ConsumerWidget {
  const AboutUpdateNotice({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final colors = MoshColors.of(context);
    final l = AppLocalizations.of(context)!;
    final candidate = ref.watch(updateCandidateProvider);
    if (candidate != null) {
      switch (ref.watch(updateInstallProvider)) {
        case final UpdateInstallDownloading download:
          return _downloading(context, l, download);
        case UpdateInstallApplying():
          return _line(context,
              icon: MoshIcons.update,
              tint: colors.primary,
              message: l.settingsAboutUpdateApplying);
        case UpdateInstallImageOpen():
          return _line(context,
              icon: MoshIcons.folder,
              tint: colors.primary,
              message: l.settingsAboutUpdateImageOpen,
              action: _button(l.settingsAboutUpdateImageShow,
                  () => ref.read(updateInstallProvider.notifier).reveal()));
        case UpdateInstallFailed():
          return _line(context,
              icon: MoshIcons.error,
              tint: colors.error,
              message: l.settingsAboutUpdateInstallFailed,
              action: _button(
                  l.settingsAboutUpdateRetry,
                  () => ref
                      .read(updateInstallProvider.notifier)
                      .start(candidate)));
        case UpdateInstallIdle():
          break;
      }
    }
    return _feed(context, ref, l, candidate);
  }

  /// Before anything is downloaded the feed decides what the notice says.
  Widget _feed(BuildContext context, WidgetRef ref, AppLocalizations l,
          UpdateCandidate? candidate) =>
      switch (ref.watch(updateCheckProvider)) {
        AsyncData(:final value?) => _line(context,
            icon: MoshIcons.update,
            tint: MoshColors.of(context).primary,
            message: l.settingsAboutUpdateAvailable(value.version),
            action: _offerUpdate(context, ref, l, candidate, value)),
        AsyncData() => _line(context,
            icon: MoshIcons.success,
            tint: MoshColors.of(context).primary,
            message: l.settingsAboutUpdateCurrent),
        AsyncError() => _line(context,
            icon: MoshIcons.error,
            tint: MoshColors.of(context).warning,
            message: l.settingsAboutUpdateFailed,
            action: _button(l.settingsAboutUpdateRetry,
                () => ref.invalidate(updateCheckProvider))),
        _ => _line(context,
            icon: MoshIcons.refresh,
            tint: MoshColors.of(context).onSurfaceMuted,
            message: l.settingsAboutUpdateChecking),
      };

  /// The artifact this host installs itself, or the release page when there is
  /// nothing to install: a button that cannot finish is worse than a link.
  Widget _offerUpdate(BuildContext context, WidgetRef ref, AppLocalizations l,
      UpdateCandidate? candidate, PublishedRelease release) {
    if (candidate == null || !ref.watch(updateApplierProvider).supported) {
      return _button(l.settingsAboutUpdateOpen,
          () => _openRelease(context, ref, l, release.pageUri));
    }
    return _button(l.settingsAboutUpdateInstall,
        () => ref.read(updateInstallProvider.notifier).start(candidate));
  }

  /// The download takes the line over: someone asked for it, so its progress is
  /// what the card is about until it finishes.
  Widget _downloading(BuildContext context, AppLocalizations l,
      UpdateInstallDownloading download) {
    final text = updateDownloadingText(l, download);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        _line(context,
            icon: MoshIcons.download,
            tint: MoshColors.of(context).primary,
            message: text),
        const SizedBox(height: MoshSpace.s2),
        MoshProgressBar(fraction: download.fraction, semanticsLabel: text),
      ],
    );
  }

  /// The line of the Update notice card: a mark, what Mosh knows about its
  /// own version and the one thing to do about it, as tall as a control.
  /// The action ends the line at the card's far edge, and takes a line of
  /// its own when a long word and a large text scale leave no room.
  Widget _line(
    BuildContext context, {
    required IconData icon,
    required Color tint,
    required String message,
    Widget? action,
  }) {
    final theme = Theme.of(context);
    return ConstrainedBox(
      constraints:
          BoxConstraints(minHeight: MoshControl.height(theme.platform)),
      // The full width, so the action can end the line at the far edge.
      child: Align(
        alignment: AlignmentDirectional.centerStart,
        child: SizedBox(
          width: double.infinity,
          child: Wrap(
            alignment: WrapAlignment.spaceBetween,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: MoshSpace.s3,
            runSpacing: MoshSpace.s1,
            children: [
              Row(
                  mainAxisSize: MainAxisSize.min,
                  spacing: MoshSpace.s3,
                  children: [
                    Icon(icon, size: MoshSpace.s5, color: tint),
                    Flexible(
                      child: Text(message,
                          style: theme.textTheme.bodyMedium?.copyWith(
                              color: MoshColors.of(context).onSurfaceVariant)),
                    ),
                  ]),
              if (action != null) action,
            ],
          ),
        ),
      ),
    );
  }

  Widget _button(String label, VoidCallback onPressed) =>
      TextButton(onPressed: onPressed, child: Text(label));

  /// A platform that refuses the page can answer false or throw — a missing
  /// handler, an unregistered plugin. Both end in the same notice rather than
  /// in an unhandled exception nobody sees.
  Future<void> _openRelease(
      BuildContext context, WidgetRef ref, AppLocalizations l, Uri page) async {
    final opened = await _tryOpen(ref, page);
    if (!opened && context.mounted) {
      ref
          .read(toasterProvider)
          .show(l.settingsAboutUpdateOpenFailed, kind: ToastKind.error);
    }
  }

  Future<bool> _tryOpen(WidgetRef ref, Uri page) async {
    try {
      return await ref.read(releasePageOpenerProvider)(page);
    } catch (_) {
      return false;
    }
  }
}

/// What a running update download says, on the card and to a screen reader:
/// its percent once the size is known, and no number before.
String updateDownloadingText(
        AppLocalizations l, UpdateInstallDownloading download) =>
    download.fraction == null
        ? l.settingsAboutUpdateDownloadingUnknown
        : l.settingsAboutUpdateDownloading(download.percent);
