import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;
import 'package:mosh/src/features/shared/toasts/toaster.dart';
import 'package:mosh/src/rust/plus/types.dart';
import 'package:url_launcher/url_launcher.dart';
import 'plus_provider.dart';
import 'plus_catalog.dart';
import 'plus_currency_checkout.dart';
import 'plus_payment_details.dart';
import 'plus_scan.dart';

/// Hands a `solana:` payment request to a wallet app on this device.
/// Injectable, so a widget test records the attempt instead of a plugin call.
typedef PlusWalletOpener = Future<bool> Function(Uri payment);

final plusWalletOpenerProvider = Provider<PlusWalletOpener>(
  (_) => (payment) => launchUrl(payment, mode: LaunchMode.externalApplication),
);

class PlusNewPayment extends ConsumerWidget {
  const PlusNewPayment(
      {super.key,
      required this.busy,
      required this.onPurchase,
      this.onSelectPurchase,
      this.onRecover,
      this.ready = true,
      this.renewal = false});
  final bool busy;
  final VoidCallback onPurchase;
  final ValueChanged<String>? onSelectPurchase;
  final VoidCallback? onRecover;
  final bool ready;
  final bool renewal;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context)!;
    final recovery = onRecover == null
        ? null
        : TextButton(
            onPressed: busy || !ready ? null : onRecover,
            child: Text(l.plusRecover));
    return ref.watch(plusCatalogProvider).when(
          loading: () => Column(children: [
            const Center(child: CircularProgressIndicator()),
            if (recovery != null) recovery,
          ]),
          error: (_, __) => Column(children: [
            Text(l.plusRetryError),
            TextButton(
                onPressed: () => ref.invalidate(plusCatalogProvider),
                child: Text(l.plusRetry)),
            if (recovery != null) recovery,
          ]),
          data: (catalog) => onSelectPurchase != null
              ? PlusCurrencyCheckout(
                  catalog: catalog,
                  busy: busy,
                  ready: ready,
                  renewal: renewal,
                  onRecover: onRecover,
                  onPurchase: onSelectPurchase!)
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  spacing: MoshSpace.s3,
                  children: [
                      Text(l.plusPrice(catalog.amount)),
                      _PilotTerms(
                          mint: catalog.mint, recipient: catalog.recipient),
                      FilledButton(
                          onPressed: busy ? null : onPurchase,
                          child: Text(l.plusCreatePayment)),
                    ]),
        );
  }
}

/// An order that is not yet a membership: what it costs, where it stands and,
/// while its payment is awaited, the ways to pay it.
class PlusPendingPayment extends StatelessWidget {
  const PlusPendingPayment(
      {super.key,
      required this.order,
      required this.busy,
      required this.onRefresh,
      this.issuedElsewhere = false});
  final PlusOrder order;

  /// Whether another device holds what issuing a paid [order] takes: the
  /// membership then arrives by sync, and the block says so.
  final bool issuedElsewhere;
  final bool busy;
  final VoidCallback onRefresh;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final awaiting = order.status == PlusPaymentStatus.awaitingPayment;
    final mainnet = order.network == 'solana-mainnet';
    final price = mainnet
        ? l.plusPaidPrice(
            formatPlusAmount(order.amountAtomic,
                decimals: order.tokenDecimals ?? 9),
            order.asset ?? '')
        : l.plusPrice(formatPlusAmount(order.amountAtomic));
    return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: MoshSpace.s4,
        children: [
          Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: MoshSpace.s1,
              children: [
                Text(price, style: Theme.of(context).textTheme.titleLarge),
                // Where the order stands, said quietly under its price.
                Text(
                    awaiting
                        ? l.plusAwaiting
                        : issuedElsewhere
                            ? l.plusIssuingElsewhere
                            : l.plusIssuing,
                    style: TextStyle(
                        color: MoshColors.of(context).onSurfaceVariant)),
              ]),
          if (!mainnet)
            _PilotTerms(mint: order.mint, recipient: order.recipient),
          if (awaiting)
            PlusScan(
                link: order.paymentUri,
                label: l.plusCreatePayment,
                scanHint: l.plusScanHint,
                phoneHint: l.plusPayOnPhoneHint),
          _PaymentActions(
              paymentUri: awaiting ? order.paymentUri : null,
              onRefresh: busy ? null : onRefresh),
          // The order names its own network, mint and recipient: the offer
          // may be off the card, or stand at another currency.
          if (mainnet) ...[
            const Divider(),
            PlusPaymentDetails.order(order),
          ],
        ]);
  }
}

/// What the devnet pilot says about a payment, in the open: it has no fold.
class _PilotTerms extends StatelessWidget {
  const _PilotTerms({required this.mint, required this.recipient});
  final String mint;
  final String recipient;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: MoshSpace.s2,
        children: [
          PlusPaymentAddresses(mint: mint, recipient: recipient),
          Text(l.plusTerm),
          Text(l.plusNetworkNotice),
        ]);
  }
}

/// What a pending order offers: checking it and, while [paymentUri] is still
/// to be paid, copying the request or, on a phone, opening it in a wallet.
class _PaymentActions extends ConsumerWidget {
  const _PaymentActions({required this.paymentUri, required this.onRefresh});
  final String? paymentUri;
  final VoidCallback? onRefresh;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context)!;
    return Wrap(spacing: MoshSpace.s2, runSpacing: MoshSpace.s2, children: [
      if (paymentUri case final uri?) ...[
        if (plusOnPhone)
          FilledButton.icon(
              onPressed: () => _open(ref, l, uri),
              icon: const Icon(MoshIcons.wallet),
              label: Text(l.plusOpenWallet)),
        OutlinedButton.icon(
            onPressed: () => _copy(ref, l, uri),
            icon: const Icon(MoshIcons.copy),
            label: Text(l.plusCopyPayment)),
      ],
      TextButton.icon(
          onPressed: onRefresh,
          icon: const Icon(MoshIcons.refresh),
          label: Text(l.plusRefresh)),
    ]);
  }

  // Read from ref before awaiting: the card can close while the platform call
  // is pending, and a ref is unusable once its widget is unmounted.
  Future<void> _open(WidgetRef ref, AppLocalizations l, String uri) async {
    final toaster = ref.read(toasterProvider);
    final openWallet = ref.read(plusWalletOpenerProvider);
    bool opened;
    try {
      opened = await openWallet(Uri.parse(uri));
    } on PlatformException {
      opened = false;
    }
    if (!opened) toaster.show(l.plusWalletNotFound, kind: ToastKind.error);
  }

  Future<void> _copy(WidgetRef ref, AppLocalizations l, String uri) async {
    final toaster = ref.read(toasterProvider);
    await Clipboard.setData(ClipboardData(text: uri));
    toaster.show(l.messageCopied);
  }
}
