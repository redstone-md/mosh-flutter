import 'package:flutter/material.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_segmented.dart';
import 'plus_catalog.dart';
import 'plus_payment_details.dart';

class PlusCurrencyCheckout extends StatefulWidget {
  const PlusCurrencyCheckout(
      {super.key,
      required this.catalog,
      required this.busy,
      required this.ready,
      required this.renewal,
      this.onRecover,
      required this.onPurchase});
  final PlusCatalog catalog;
  final bool busy;
  final bool ready;
  final bool renewal;
  final ValueChanged<String> onPurchase;
  final VoidCallback? onRecover;
  @override
  State<PlusCurrencyCheckout> createState() => _PlusCurrencyCheckoutState();
}

class _PlusCurrencyCheckoutState extends State<PlusCurrencyCheckout> {
  String _asset = 'USDC';
  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final asset = widget.catalog.assets.firstWhere((a) => a.id == _asset);
    final text = Theme.of(context).textTheme;
    return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: MoshSpace.s4,
        children: [
          // The currencies stand beside the price, and under it where the
          // card is too narrow for both.
          Wrap(
              alignment: WrapAlignment.spaceBetween,
              crossAxisAlignment: WrapCrossAlignment.center,
              spacing: MoshSpace.s3,
              runSpacing: MoshSpace.s3,
              children: [
                Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(l.plusPaidPrice(asset.amount, asset.id),
                          style: text.titleLarge),
                      Text(l.plusOneTimeHint, style: text.bodySmall),
                    ]),
                _currencies(l),
              ]),
          _actions(l, asset),
          const Divider(),
          PlusPaymentDetails.offer(widget.catalog, asset),
        ]);
  }

  Widget _currencies(AppLocalizations l) => MoshSegmented<String>(
      semanticLabel: l.plusCurrency,
      segments: [
        for (final item in widget.catalog.assets) MoshSegment(item.id, item.id)
      ],
      selected: _asset,
      onChanged:
          widget.busy ? null : (asset) => setState(() => _asset = asset));

  Widget _actions(AppLocalizations l, PlusAsset asset) => Wrap(
          spacing: MoshSpace.s2,
          runSpacing: MoshSpace.s2,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            FilledButton(
                onPressed: widget.busy ||
                        !widget.ready ||
                        !widget.catalog.purchasesEnabled
                    ? null
                    : () => widget.onPurchase(asset.id),
                child: Text(!widget.catalog.purchasesEnabled
                    ? l.plusSalesPaused
                    : widget.renewal
                        ? l.plusRenew
                        : l.plusBuy)),
            if (widget.onRecover != null)
              TextButton(
                  onPressed:
                      widget.busy || !widget.ready ? null : widget.onRecover,
                  child: Text(l.plusRecover)),
          ]);
}
