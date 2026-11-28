import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/rust/plus/types.dart';
import 'plus_provider.dart';
import 'plus_state.dart';
import 'plus_checkout.dart';
import 'plus_membership_status.dart';
import 'plus_recovery_panel.dart';

/// The mainnet Mosh+ card under its header: what the account holds, then
/// what is being bought or recovered, each part set off by a divider.
class PlusMainnetSettings extends ConsumerWidget {
  const PlusMainnetSettings({super.key, required this.value});
  final PlusState value;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context)!;
    final canPurchase = ref.watch(plusCanPurchaseProvider);
    final held = _held(ref, l);
    final purchase = _purchase(ref, l, canPurchase);
    return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: MoshSpace.s4,
        children: [
          ...held,
          for (final (index, block) in purchase.indexed) ...[
            if (index > 0 || held.isNotEmpty) const Divider(),
            block,
          ],
          if (!canPurchase) Text(l.plusMainnetPrivacy),
        ]);
  }

  /// The membership and the periods already paid for.
  List<Widget> _held(WidgetRef ref, AppLocalizations l) {
    final snapshot = value.snapshot;
    return [
      if (snapshot.active)
        PlusMembershipStatus(
            snapshot: snapshot,
            busy: value.busy,
            onVisibility: ref.read(plusProvider.notifier).visibility),
      if (!snapshot.active && snapshot.nextActiveFromMs != null)
        Text(l.plusNextPeriod(formatPlusDate(snapshot.nextActiveFromMs!))),
      if (snapshot.reservedUntilMs != null &&
          snapshot.reservedUntilMs! > (snapshot.expiresAtMs ?? BigInt.zero))
        Text(l.plusReservedThrough(formatPlusDate(snapshot.reservedUntilMs!))),
    ];
  }

  /// Orders on their way to a membership, a recovery, and the offer. A
  /// payment being awaited and a recovery under way each take the offer's
  /// place: it returns when they are over.
  List<Widget> _purchase(WidgetRef ref, AppLocalizations l, bool canPurchase) {
    final snapshot = value.snapshot;
    final controller = ref.read(plusProvider.notifier);
    final recovery = snapshot.recovery;
    final recoveryIds = recovery?.orders.map((order) => order.id).toSet() ?? {};
    final pending = [
      for (final order in snapshot.orders)
        if (snapshot.unissuedOrderIds.contains(order.id) &&
            order.accessToken != null &&
            !recoveryIds.contains(order.id))
          order
    ];
    final offer = !pending.any(
            (order) => order.status == PlusPaymentStatus.awaitingPayment) &&
        (recovery == null || !plusRecoveryOpen(recovery));
    final checkout = [
      if (snapshot.checkoutIntent != null)
        TextButton(
            onPressed: value.busy ? null : controller.cancelCheckout,
            child: Text(l.plusCancelSetup)),
      if (!snapshot.checkoutReady) Text(l.plusWaitingSync),
      if (offer)
        PlusNewPayment(
            busy: value.busy,
            onPurchase: controller.purchase,
            ready: snapshot.checkoutReady,
            renewal: snapshot.active,
            onRecover: controller.recover,
            onSelectPurchase: controller.purchase),
    ];
    return [
      for (final order in pending)
        PlusPendingPayment(
            order: order, busy: value.busy, onRefresh: controller.refresh),
      if (recovery != null)
        PlusRecoveryPanel(
            session: recovery, busy: value.busy, onRefresh: controller.refresh),
      if (!canPurchase)
        Text(l.plusUnavailable)
      else if (checkout.isNotEmpty)
        Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: MoshSpace.s4,
            children: checkout),
    ];
  }
}
