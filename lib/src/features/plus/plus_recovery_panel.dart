import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;
import 'package:mosh/src/features/shared/code_plate.dart';
import 'package:mosh/src/rust/plus/recovery_types.dart';
import 'package:url_launcher/url_launcher.dart';
import 'plus_scan.dart';

/// Whether the wallet can still confirm [session]; a lapsed one is started
/// again from the offer.
bool plusRecoveryOpen(PlusRecoverySession session) =>
    session.expiresAtMs.toInt() > DateTime.now().millisecondsSinceEpoch;

class PlusRecoveryPanel extends StatelessWidget {
  const PlusRecoveryPanel(
      {super.key,
      required this.session,
      required this.busy,
      required this.onRefresh});
  final PlusRecoverySession session;
  final bool busy;
  final VoidCallback onRefresh;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    if (!plusRecoveryOpen(session)) return Text(l.plusRecoveryExpired);
    final url = session.url;
    return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: MoshSpace.s4,
        children: [
          Text(l.plusRestoreTerms,
              style: TextStyle(color: MoshColors.of(context).onSurfaceVariant)),
          CodePlate(label: l.plusDeviceCode, code: session.code),
          if (url != null)
            PlusScan(
                link: url,
                label: l.plusRecover,
                scanHint: l.plusRecoveryWaiting,
                phoneHint: l.plusRecoveryOnPhone),
          Wrap(spacing: MoshSpace.s2, runSpacing: MoshSpace.s2, children: [
            if (url != null) ..._linkActions(l, url),
            TextButton.icon(
                onPressed: busy ? null : onRefresh,
                icon: const Icon(MoshIcons.refresh),
                label: Text(l.refreshStatus)),
          ]),
          if (session.completedOrders > 0)
            Text(l.plusRecoveryFinished(session.completedOrders.toString())),
        ]);
  }

  /// A phone opens the page in its own wallet first; the desktop, which
  /// shows the QR, first copies the link.
  List<Widget> _linkActions(AppLocalizations l, String url) {
    void open() =>
        launchUrl(Uri.parse(url), mode: LaunchMode.externalApplication);
    const openIcon = Icon(MoshIcons.openExternal);
    final copy = OutlinedButton.icon(
        onPressed: () => Clipboard.setData(ClipboardData(text: url)),
        icon: const Icon(MoshIcons.copy),
        label: Text(l.plusCopyRecovery));
    return plusOnPhone
        ? [
            FilledButton.icon(
                onPressed: open,
                icon: openIcon,
                label: Text(l.plusOpenRecovery)),
            copy,
          ]
        : [
            copy,
            OutlinedButton.icon(
                onPressed: open,
                icon: openIcon,
                label: Text(l.plusOpenRecovery)),
          ];
  }
}
