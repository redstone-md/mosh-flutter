import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/shared/toasts/toaster.dart';
import 'package:mosh/src/features/vpn/vpn_bypass_blocked_provider.dart';

/// Says once, as a toast, that the VPN started blocking the bypass. The
/// same outage otherwise looks like the network's fault, and the cure is a
/// setting the person owns. Settings keeps the standing explanation.
class VpnBypassBlockedAnnouncer extends ConsumerWidget {
  const VpnBypassBlockedAnnouncer({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    ref.listen(vpnBypassBlockedProvider, (before, blocked) {
      final l = AppLocalizations.of(context);
      if (blocked && before != true && l != null) {
        ref
            .read(toasterProvider)
            .show(l.vpnBypassBlockedToast, kind: ToastKind.error);
      }
    });
    return child;
  }
}
