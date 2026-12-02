import 'package:flutter/material.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/device_link/device_link_qr.dart';
import 'package:mosh/src/features/shared/mosh_dialog.dart';
import 'package:mosh/src/features/shared/mosh_dialog_route.dart';

/// Shows the contact [link] as a QR for another phone's camera. The QR
/// encodes exactly the string the Copy button copies.
Future<void> showContactAddressQr(BuildContext context, String link) {
  final l = AppLocalizations.of(context)!;
  return showMoshDialog<void>(
    context: context,
    barrierLabel: l.dialogClose,
    builder: (_) => MoshDialog(
      title: l.contactAddressQrTitle,
      closeLabel: l.dialogClose,
      content: DeviceLinkQr(uri: link, label: l.contactAddressQrTitle),
    ),
  );
}
