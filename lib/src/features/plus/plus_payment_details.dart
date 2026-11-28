import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;
import 'package:mosh/src/features/shared/mosh_disclosure.dart';
import 'package:mosh/src/features/shared/value_row.dart';
import 'package:url_launcher/url_launcher.dart';
import 'package:mosh/src/rust/plus/types.dart';
import 'plus_catalog.dart';
import 'plus_provider.dart';

/// Full payment and privacy information stays available before and during a
/// mainnet checkout, folded under one line. The network, [mint] and
/// [recipient] are those of the offer or of an order; the catalog adds only
/// its links.
class PlusPaymentDetails extends ConsumerWidget {
  /// What the offer in [asset] would be paid with.
  PlusPaymentDetails.offer(PlusCatalog catalog, PlusAsset asset, {super.key})
      : network = catalog.network,
        mint = asset.mint,
        recipient = catalog.recipient,
        storageId = 'plus-payment-details',
        oneTime = false;

  /// What [order] is paid with. The offer says beside its price that the
  /// payment is a single one; an order says it here.
  PlusPaymentDetails.order(PlusOrder order, {super.key})
      : network = order.network,
        mint = order.mint,
        recipient = order.recipient,
        storageId = 'plus-payment-details:${order.id}',
        oneTime = true;

  final String network;
  final String mint;
  final String recipient;

  /// Names the fold's own storage slot: one per fold on the screen.
  final String storageId;
  final bool oneTime;

  /// A network by the name its wallets show; one not known here by its id.
  static String _networkName(String network) => switch (network) {
        'solana-mainnet' => 'Solana Mainnet',
        'solana-devnet' => 'Solana Devnet',
        _ => network,
      };

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context)!;
    final small = Theme.of(context).textTheme.bodySmall;
    final catalog = ref.watch(plusCatalogProvider).value;
    final links = {
      l.plusPurchaseTerms: catalog?.termsUrl,
      l.plusPaymentSupport: catalog?.supportUrl,
    };
    // Expansion and selectable text scrolling need independent storage slots.
    return MoshDisclosure(
      key: PageStorageKey(storageId),
      label: l.plusPaymentDetails,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(
            MoshSpace.s3, MoshSpace.s4, MoshSpace.s3, 0),
        child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: MoshSpace.s2,
            children: [
              ValueRow(label: l.plusNetwork, value: _networkName(network)),
              PlusPaymentAddresses(mint: mint, recipient: recipient),
              if (oneTime) Text(l.plusOneTimeHint, style: small),
              Text(l.plusSupportTerm, style: small),
              Text(l.plusMainnetPrivacy, style: small),
              if (links.values.any((url) => url != null))
                Wrap(
                    spacing: MoshSpace.s2,
                    runSpacing: MoshSpace.s2,
                    children: [
                      for (final MapEntry(key: label, value: url)
                          in links.entries)
                        if (url != null)
                          TextButton(
                              onPressed: () => launchUrl(url,
                                  mode: LaunchMode.externalApplication),
                              child: Text(label)),
                    ]),
            ]),
      ),
    );
  }
}

/// Where a payment goes: the token's mint and the recipient, each under its
/// name and selectable in full.
class PlusPaymentAddresses extends StatelessWidget {
  const PlusPaymentAddresses(
      {super.key, required this.mint, required this.recipient});
  final String mint;
  final String recipient;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final style = Theme.of(context).textTheme.bodyMedium!;
    final muted =
        style.copyWith(color: MoshColors.of(context).onSurfaceVariant);
    return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: MoshSpace.s2,
        children: [
          for (final (label, slot, address) in [
            (l.plusMint, 'plus-mint', mint),
            (l.plusRecipient, 'plus-recipient', recipient),
          ])
            Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              Text(label, style: muted),
              SelectableText(address,
                  key: PageStorageKey('$slot:$address'), style: style),
            ]),
        ]);
  }
}
