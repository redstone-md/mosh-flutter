import 'package:mosh/src/state/notifications_provider.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show PlatformException;
import 'package:mosh/src/platform/android_waiting_platform.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/diagnostics/field_log_button.dart';
import 'package:mosh/src/features/vpn/vpn_consent_overlay.dart';
import 'package:mosh/src/state/auto_poll_provider.dart';

import 'first_run_provider.dart';
import 'package:mosh/src/features/background/android_waiting_owner.dart';
import 'first_run_wizard.dart';

/// Keep conversation routes unmounted until local setup is durable. The router
/// retains a deep link received during setup and mounts it on completion.
class FirstRunGate extends ConsumerWidget {
  const FirstRunGate({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    if (!ref.watch(firstRunEnabledProvider)) return _ready(ref);
    final profile = ref.watch(firstRunProfileProvider);
    return profile.when(
      loading: () =>
          const Material(child: Center(child: CircularProgressIndicator())),
      error: (_, __) => _error(context, ref),
      data: (profile) => profile.completed
          ? _ready(ref)
          : Navigator(
              pages: [
                MaterialPage<void>(child: FirstRunWizard(profile: profile))
              ],
              onDidRemovePage: (_) {},
            ),
    );
  }

  Widget _ready(WidgetRef ref) {
    final waiting = ref.watch(androidWaitingOwnerProvider);
    if (waiting != null) {
      final ready = ref.watch(_backgroundReadyProvider);
      if (ready.isLoading) {
        return const Material(
            child: Center(child: CircularProgressIndicator()));
      }
    }
    ref.watch(autoPollProvider);
    return ref.watch(firstRunShownProvider)
        ? child
        : VpnConsentOverlay(child: child);
  }

  Widget _error(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context)!;
    return Material(
        child: Center(
            child: Padding(
      padding: const EdgeInsets.all(24),
      child: Column(mainAxisSize: MainAxisSize.min, children: [
        Text(l.firstRunLoadError, textAlign: TextAlign.center),
        const SizedBox(height: 16),
        OutlinedButton(
            onPressed: () => ref.invalidate(firstRunProfileProvider),
            child: Text(l.deviceLinkRetry)),
        const SizedBox(height: 8),
        // Settings are out of reach here; the log says which read failed.
        const FieldLogButton(),
      ]),
    )));
  }
}

// Setup is durable before _ready is reached. Attach before any UI poll opens
// ordinary mesh work; the service choice remains independently user-controlled.
final _backgroundReadyProvider = FutureProvider<void>((ref) async {
  final waiting = ref.read(androidWaitingOwnerProvider);
  if (waiting == null) return;
  final firstRun = waiting.platform.state?.setupComplete != true &&
      waiting.platform.state?.interactive == true;
  if (firstRun) await ref.read(notificationsReadyProvider.future);
  await waiting.attach(setupCompleted: true);
  if (firstRun) await _offerBatteryExemption(waiting.platform);
});

/// First run asks once to keep the background connection out of battery
/// optimization, where it waits. Last, as Android's dialog pauses Mosh; a
/// refusal or a failure leaves the chat list's delivery notice to offer it.
Future<void> _offerBatteryExemption(AndroidWaitingPlatform platform) async {
  final state = platform.state;
  if (state == null ||
      !state.waitingEnabled ||
      state.batteryExempt ||
      state.batteryExemptionOffered) {
    return;
  }
  try {
    await platform.requestBatteryExemption();
  } on PlatformException {
    // Not interactive any more: the notice offers it again.
  }
}
