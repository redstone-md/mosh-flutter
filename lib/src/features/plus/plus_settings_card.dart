import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/distribution_channel_provider.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/settings/settings_card.dart';
import 'package:mosh/src/rust/plus/types.dart';
import 'plus_checkout.dart';
import 'plus_provider.dart';
import 'plus_state.dart';
import 'plus_mainnet_settings.dart';
import 'plus_membership_status.dart';

class PlusSettingsCard extends ConsumerStatefulWidget {
  const PlusSettingsCard({super.key});

  @override
  ConsumerState<PlusSettingsCard> createState() => _PlusSettingsCardState();
}

class _PlusSettingsCardState extends ConsumerState<PlusSettingsCard> {
  PlusController? _controller;
  @override
  void initState() {
    super.initState();
    if (ref.read(plusCanPurchaseProvider)) {
      final controller = ref.read(plusProvider.notifier);
      controller.openCheckout();
      _controller = controller;
    }
  }

  @override
  void dispose() {
    _controller?.closeCheckout();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final config = ref.watch(plusConfigProvider);
    if (!config.enabled) return const SizedBox.shrink();
    final l = AppLocalizations.of(context)!;
    // The Mosh+ card stands its blocks 16 px apart, the header among them.
    return SettingsSurface(
        child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: MoshSpace.s4,
            children: [
          SettingsCardHeader(
              icon: MoshIcons.plus,
              title: 'Mosh+',
              subtitle: config.mainnet ? l.plusSupportHint : l.plusPilotHint),
          ref.watch(plusProvider).when(
                loading: () => const Center(child: CircularProgressIndicator()),
                error: (_, __) => _retry(l, () => ref.invalidate(plusProvider)),
                data: (value) =>
                    ref.watch(distributionChannelProvider).sellsPlus
                        ? _content(ref, value, config, l)
                        : _membership(value, l),
              ),
        ]));
  }

  Widget _content(
      WidgetRef ref, PlusState value, PlusConfig config, AppLocalizations l) {
    final snapshot = value.snapshot;
    final controller = ref.read(plusProvider.notifier);
    if (config.mainnet) {
      return _blocks([
        PlusMainnetSettings(value: value),
        if (value.error != null) _retry(l, controller.refresh),
      ]);
    }
    final expiry = snapshot.expiresAtMs;
    return _blocks([
      if (snapshot.active) ...[
        PlusMembershipStatus(
            snapshot: snapshot,
            busy: value.busy,
            onVisibility: controller.visibility),
      ] else if (snapshot.order case final order? when _pending(order))
        PlusPendingPayment(
            order: order, busy: value.busy, onRefresh: controller.refresh)
      else ...[
        if (expiry != null) Text(l.plusExpired),
        if (ref.watch(plusCanPurchaseProvider))
          PlusNewPayment(busy: value.busy, onPurchase: controller.purchase)
        else
          Text(l.plusUnavailable),
      ],
      if (value.error != null) _retry(l, controller.refresh),
      Text(l.plusPrivacyHint),
    ]);
  }

  /// A store that does not sell Mosh+ shows only what this device holds: a
  /// membership bought elsewhere arrives through device sync.
  Widget _membership(PlusState value, AppLocalizations l) {
    final controller = ref.read(plusProvider.notifier);
    return _blocks([
      if (value.snapshot.active)
        PlusMembershipStatus(
            snapshot: value.snapshot,
            busy: value.busy,
            onVisibility: controller.visibility)
      else
        Text(l.plusInactive),
      if (value.error != null) _retry(l, controller.refresh),
    ]);
  }

  Widget _blocks(List<Widget> children) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: MoshSpace.s4,
      children: children);

  bool _pending(PlusOrder order) =>
      order.status == PlusPaymentStatus.awaitingPayment ||
      (order.expiresAtMs?.toInt() ?? 0) > DateTime.now().millisecondsSinceEpoch;

  Widget _retry(AppLocalizations l, VoidCallback retry) => Column(children: [
        Text(l.plusRetryError),
        TextButton(onPressed: retry, child: Text(l.plusRetry))
      ]);
}
