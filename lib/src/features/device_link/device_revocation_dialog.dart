import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/shared/confirm_dialog.dart';
import 'package:mosh/src/features/shared/conversation_action_error.dart';
import 'package:mosh/src/features/shared/toasts/toaster.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';
import 'package:mosh/src/state/gateway_provider.dart';

Future<bool> confirmDeviceRemoval(BuildContext context, String name) async {
  final l = AppLocalizations.of(context)!;
  return showConfirmDialog(
    context: context,
    title: l.deviceLinkRemoveTitle(name),
    body: l.deviceLinkRemoveBody,
    cancelLabel: l.dialogCancel,
    confirmLabel: l.deviceLinkRemove,
  );
}

/// After a device is removed. It keeps the contact address, so links already
/// shared reach it until the address is reset (ADR 0056). The address is
/// permanent, so the reset is offered, never done on its own, and only when
/// there is an address.
Future<void> offerAddressReset(BuildContext context, WidgetRef ref) async {
  final l = AppLocalizations.of(context)!;
  final toaster = context.toaster;
  try {
    if (!await ref.read(bridgeFacadeProvider).hasContactAddress() ||
        !context.mounted) {
      return;
    }
    final reset = await showConfirmDialog(
      context: context,
      title: l.deviceLinkResetAddressTitle,
      body: l.deviceLinkResetAddressBody,
      cancelLabel: l.deviceLinkResetAddressLater,
      confirmLabel: l.contactAddressReset,
    );
    if (reset) await ref.read(contactAddressProvider.notifier).reset();
  } catch (error) {
    toaster.show(ConversationActionError.of(error).describe(l),
        kind: ToastKind.error);
  }
}
