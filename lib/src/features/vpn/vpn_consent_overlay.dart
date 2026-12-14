import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/vpn/network_choice_apply.dart';
import 'package:mosh/src/features/vpn/vpn_consent_modal.dart';
import 'package:mosh/src/platform/desktop_app_relauncher.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

/// Wraps [child] with a top-level [VpnConsentModal] overlay. Place via
/// `MaterialApp.router(builder: ...)` so the prompt sits above every route.
class VpnConsentOverlay extends ConsumerWidget {
  const VpnConsentOverlay({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context);
    final relauncher = DesktopAppRelauncherScope.of(context);
    final apply = NetworkChoiceApply.of(relauncher);
    // The modal returns `SizedBox.shrink()` when it has nothing to ask, so
    // the Stack is effectively pass-through except while a prompt is up.
    return Stack(
      textDirection: TextDirection.ltr,
      children: [
        child,
        if (l != null && apply.prompts)
          VpnConsentModal(
            bridge: ref.watch(bridgeFacadeProvider),
            l: l,
            onAccept: relauncher.relaunch,
            appliesLive: apply.isLive,
          ),
      ],
    );
  }
}
