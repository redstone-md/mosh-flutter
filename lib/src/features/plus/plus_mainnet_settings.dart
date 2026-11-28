import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/rust/plus/types.dart';
import 'plus_provider.dart';
import 'plus_state.dart';
import 'plus_checkout.dart';
import 'plus_membership_status.dart';
import 'plus_order_progress.dart';
import 'plus_recovery_panel.dart';

/// The mainnet Mosh+ card under its header: what the account holds, then
/// what is being bought or recovered, each part set off by a divider.
class PlusMainnetSettings extends ConsumerStatefulWidget {
  const PlusMainnetSettings({super.key, required this.value});
  final PlusState value;

  @override
  ConsumerState<PlusMainnetSettings> createState() =>
      _PlusMainnetSettingsState();
}

class _PlusMainnetSettingsState extends ConsumerState<PlusMainnetSettings> {
  /// Asked for beside a payment that is awaited: the offer then stays on the
  /// card for as long as the card does.
  bool _otherWay = false;

  PlusState get _value => widget.value;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final canPurchase = ref.watch(plusCanPurchaseProvider);
    final held = _held(l);
    final purchase = _purchase(l, canPurchase);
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
  List<Widget> _held(AppLocalizations l) {
    final snapshot = _value.snapshot;
    return [
      if (snapshot.active)
        PlusMembershipStatus(
            snapshot: snapshot,
            busy: _value.busy,
            onVisibility: ref.read(plusProvider.notifier).visibility),
      if (!snapshot.active && snapshot.nextActiveFromMs != null)
        Text(l.plusNextPeriod(formatPlusDate(snapshot.nextActiveFromMs!))),
      if (snapshot.reservedUntilMs != null &&
          snapshot.reservedUntilMs! > (snapshot.expiresAtMs ?? BigInt.zero))
        Text(l.plusReservedThrough(formatPlusDate(snapshot.reservedUntilMs!))),
    ];
  }

  /// Orders on their way to a membership, a recovery, and the checkout. A
  /// paid order whose period has ended is on its way nowhere and is left out.
  List<Widget> _purchase(AppLocalizations l, bool canPurchase) {
    final snapshot = _value.snapshot;
    final controller = ref.read(plusProvider.notifier);
    final recovery = snapshot.recovery;
    final recoveryIds = recovery?.orders.map((order) => order.id).toSet() ?? {};
    final pending = [
      for (final order in snapshot.orders)
        if (snapshot.unissuedOrderIds.contains(order.id) &&
            order.accessToken != null &&
            !recoveryIds.contains(order.id) &&
            plusOrderOpen(order))
          order
    ];
    final awaiting = pending
        .any((order) => order.status == PlusPaymentStatus.awaitingPayment);
    final checkout = !canPurchase
        ? [Text(l.plusUnavailable)]
        : _checkout(l,
            awaiting: awaiting,
            recovering: recovery != null && plusRecoveryOpen(recovery));
    return [
      for (final order in pending)
        PlusPendingPayment(
            order: order,
            busy: _value.busy,
            onRefresh: controller.refresh,
            issuedElsewhere: !snapshot.issuableOrderIds.contains(order.id)),
      if (recovery != null)
        PlusRecoveryPanel(
            session: recovery,
            busy: _value.busy,
            onRefresh: controller.refresh),
      if (checkout.isNotEmpty)
        Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: MoshSpace.s4,
            children: checkout),
    ];
  }

  /// The offer and what stands in its way. A recovery under way takes the
  /// offer's place until it is over. A payment being awaited does too, and
  /// leaves one press to bring the offer back: an order nobody pays stays.
  List<Widget> _checkout(AppLocalizations l,
      {required bool awaiting, required bool recovering}) {
    final snapshot = _value.snapshot;
    final controller = ref.read(plusProvider.notifier);
    final offer = !recovering && (!awaiting || _otherWay);
    return [
      if (snapshot.checkoutIntent != null)
        TextButton(
            onPressed: _value.busy ? null : controller.cancelCheckout,
            child: Text(l.plusCancelSetup)),
      if (!snapshot.checkoutReady) Text(l.plusWaitingSync),
      if (offer)
        PlusNewPayment(
            busy: _value.busy,
            onPurchase: controller.purchase,
            ready: snapshot.checkoutReady,
            renewal: snapshot.active,
            onRecover: controller.recover,
            onSelectPurchase: controller.purchase)
      else if (!recovering)
        Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
                onPressed: () => setState(() => _otherWay = true),
                child: Text(l.plusPayAnotherWay))),
    ];
  }
}
