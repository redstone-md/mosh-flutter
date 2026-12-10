import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/shared/mosh_notice.dart';
import 'package:mosh/src/platform/android_waiting_platform.dart';
import 'package:mosh/src/state/notifications_provider.dart';

import 'android_waiting_owner.dart';

/// Why messages may reach this Android phone late, most urgent first.
enum DeliveryProblem {
  notificationsOff,
  noBackground,
  serviceStopped,
  batteryRestricted;

  /// The problem `state` shows, or null while messages come on time. Without
  /// background waiting only a push service brings them, and the battery
  /// matters only to the connection that waits.
  static DeliveryProblem? of(AndroidWaitingState state) {
    if (!state.setupComplete) return null;
    if (!state.notificationsAllowed) return notificationsOff;
    if (!state.waitingEnabled) return state.pushAvailable ? null : noBackground;
    if (!state.serviceRunning &&
        state.restriction == 'serviceStartRestricted') {
      return serviceStopped;
    }
    if (!state.batteryExempt) return batteryRestricted;
    return null;
  }

  String detail(AppLocalizations l) => switch (this) {
        notificationsOff => l.deliveryNotificationsOff,
        noBackground => l.deliveryNoBackground,
        serviceStopped => l.deliveryServiceStopped,
        batteryRestricted => l.deliveryBatteryRestricted,
      };

  String action(AppLocalizations l) => switch (this) {
        noBackground => l.deliveryTurnOn,
        serviceStopped => l.deliveryRestart,
        notificationsOff || batteryRestricted => l.deliveryAllow,
      };

  /// The one action that removes this cause.
  Future<void> fix(WidgetRef ref, AndroidWaitingOwner owner) async {
    final platform = owner.platform;
    switch (this) {
      case notificationsOff:
        await allowNotifications(ref, platform);
      case noBackground || serviceStopped:
        await platform.enable();
        await owner.refresh();
      case batteryRestricted:
        await platform.requestBatteryExemption();
    }
  }
}

/// The chat list's banner while messages may arrive late, with the one
/// action that puts it right, and the gap under it to the rows. It stays
/// until the cause is gone.
class DeliveryNotice extends ConsumerStatefulWidget {
  const DeliveryNotice({super.key});

  @override
  ConsumerState<DeliveryNotice> createState() => _DeliveryNoticeState();
}

class _DeliveryNoticeState extends ConsumerState<DeliveryNotice> {
  bool _busy = false;

  @override
  Widget build(BuildContext context) {
    final owner = ref.watch(androidWaitingOwnerProvider);
    if (owner == null) return const SizedBox.shrink();
    return ListenableBuilder(
      listenable: owner.platform,
      builder: (context, _) {
        final state = owner.platform.state;
        final problem = state == null ? null : DeliveryProblem.of(state);
        if (problem == null) return const SizedBox.shrink();
        final l = AppLocalizations.of(context)!;
        return Padding(
            padding: const EdgeInsets.only(bottom: MoshSpace.s2),
            child: MoshNotice(
              tone: MoshNoticeTone.warning,
              icon: MoshIcons.warning,
              title: l.deliveryDelayedTitle,
              detail: problem.detail(l),
              actionLabel: problem.action(l),
              busy: _busy,
              onAction: _busy ? null : () => _fix(owner, problem),
            ));
      },
    );
  }

  Future<void> _fix(AndroidWaitingOwner owner, DeliveryProblem problem) async {
    setState(() => _busy = true);
    try {
      await problem.fix(ref, owner);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }
}

/// Asks for notifications again. Android asks only until the user refused
/// twice; after that only its settings turn them back on.
Future<void> allowNotifications(
    WidgetRef ref, AndroidWaitingPlatform platform) async {
  ref.invalidate(notificationsReadyProvider);
  await ref.read(notificationsReadyProvider.future);
  await platform.refresh();
  if (platform.state?.notificationsAllowed != true) {
    await platform.openNotificationSettings();
  }
}
