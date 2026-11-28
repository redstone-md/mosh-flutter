import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/features/device_link/device_link_qr.dart';

/// Whether Mosh runs on a phone. A phone holds the wallet itself: it opens a
/// link in the wallet and has no use for a QR on its own screen.
bool get plusOnPhone => MoshControl.touch(defaultTargetPlatform);

/// How a payment or recovery [link] reaches the wallet: a QR to scan with a
/// phone and a line about it, or on a phone only the line about its buttons.
class PlusScan extends StatelessWidget {
  const PlusScan(
      {super.key,
      required this.link,
      required this.label,
      required this.scanHint,
      required this.phoneHint});
  final String link;

  /// Names the QR to a screen reader.
  final String label;
  final String scanHint;
  final String phoneHint;

  @override
  Widget build(BuildContext context) {
    final small = Theme.of(context).textTheme.bodySmall;
    if (plusOnPhone) return Text(phoneHint, style: small);
    return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: MoshSpace.s3,
        children: [
          DeviceLinkQr(uri: link, label: label),
          // The line belongs to the QR and is centred under it.
          Text(scanHint, style: small, textAlign: TextAlign.center),
        ]);
  }
}
