import 'package:flutter/material.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/device_link/device_link_qr.dart';
import 'package:mosh/src/features/shared/mosh_dialog.dart';
import 'package:mosh/src/features/shared/mosh_dialog_route.dart';

/// Shows [qr], the contact link with a one-time secret, for another phone's
/// camera. Copy gives the link alone, so only a scan of this screen makes
/// the chat trusted on both sides (MOSH-175).
Future<void> showContactAddressQr(BuildContext context, String qr) {
  final l = AppLocalizations.of(context)!;
  return showMoshDialog<void>(
    context: context,
    barrierLabel: l.dialogClose,
    builder: (_) => MoshDialog(
      title: l.contactAddressQrTitle,
      closeLabel: l.dialogClose,
      content: DeviceLinkQr(uri: qr, label: l.contactAddressQrTitle),
    ),
  );
}
