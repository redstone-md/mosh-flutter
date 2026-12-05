import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;
import 'package:mosh/src/features/contact/contact_address_qr.dart';
import 'package:mosh/src/features/shared/confirm_dialog.dart';
import 'package:mosh/src/features/shared/conversation_action_error.dart';
import 'package:mosh/src/features/shared/link_field.dart';
import 'package:mosh/src/features/shared/mosh_notice.dart';
import 'package:mosh/src/features/shared/toasts/toaster.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';

/// "My address": the lasting link anyone can open to send a message
/// request, shown in full like an invitation, with Copy, QR and Reset. Its
/// failures stay on the card, so one-time invitations beside it keep
/// working when the address is unavailable.
class ContactAddressCard extends ConsumerStatefulWidget {
  const ContactAddressCard({super.key});

  @override
  ConsumerState<ContactAddressCard> createState() => _ContactAddressCardState();
}

class _ContactAddressCardState extends ConsumerState<ContactAddressCard> {
  /// The link the Copy button last copied; another link shows Copy again.
  String? _copied;
  bool _resetting = false;

  Future<void> _copy(String link) async {
    final toaster = context.toaster;
    final copied = AppLocalizations.of(context)!.messageCopied;
    await Clipboard.setData(ClipboardData(text: link));
    if (!mounted) return;
    setState(() => _copied = link);
    toaster.show(copied, kind: ToastKind.success);
  }

  Future<void> _reset() async {
    final l = AppLocalizations.of(context)!;
    final address = ref.read(contactAddressProvider.notifier);
    final toaster = context.toaster;
    final confirmed = await showConfirmDialog(
      context: context,
      title: l.contactAddressResetTitle,
      body: l.contactAddressResetBody,
      cancelLabel: l.dialogCancel,
      confirmLabel: l.contactAddressReset,
    );
    if (!confirmed || !mounted) return;
    setState(() => _resetting = true);
    try {
      await address.reset();
    } catch (error) {
      toaster.show(ConversationActionError.of(error).describe(l),
          kind: ToastKind.error);
    } finally {
      if (mounted) setState(() => _resetting = false);
    }
  }

  Future<void> _showQr() async {
    final l = AppLocalizations.of(context)!;
    final toaster = context.toaster;
    try {
      final qr = await ref.read(contactAddressProvider.notifier).qr();
      if (mounted) await showContactAddressQr(context, ref, qr);
    } catch (error) {
      toaster.show(ConversationActionError.of(error).describe(l),
          kind: ToastKind.error);
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    return switch (ref.watch(contactAddressProvider)) {
      AsyncData(value: final link) => _address(context, l, link),
      AsyncError(:final error) => MoshNotice(
          tone: MoshNoticeTone.neutral,
          icon: MoshIcons.linkOff,
          title: l.contactAddressTitle,
          detail: ConversationActionError.of(error).describe(l),
          inline: true,
        ),
      _ => const SizedBox.shrink(),
    };
  }

  Widget _address(BuildContext context, AppLocalizations l, String link) {
    final theme = Theme.of(context);
    final colors = MoshColors.of(context);
    final copied = _copied == link;
    final secondary = OutlinedButton.styleFrom(
      foregroundColor: colors.onSurface,
      minimumSize: const Size(0, 40),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(l.contactAddressTitle, style: theme.textTheme.titleSmall),
        const SizedBox(height: 4),
        Text(l.contactAddressDetail,
            style: theme.textTheme.bodySmall
                ?.copyWith(color: colors.onSurfaceMuted)),
        const SizedBox(height: 12),
        LinkField(uri: link, onCopy: _resetting ? null : () => _copy(link)),
        const SizedBox(height: 14),
        Wrap(spacing: 12, runSpacing: 8, children: [
          OutlinedButton.icon(
            onPressed: _resetting ? null : () => _copy(link),
            icon: Icon(copied ? MoshIcons.check : MoshIcons.copy, size: 18),
            label: Text(copied ? l.onboardCopied : l.contactAddressCopy),
            style: secondary,
          ),
          OutlinedButton.icon(
            onPressed: _resetting ? null : _showQr,
            icon: const Icon(MoshIcons.qr, size: 18),
            label: Text(l.contactAddressQr),
            style: secondary,
          ),
          OutlinedButton.icon(
            onPressed: _resetting ? null : _reset,
            icon: const Icon(MoshIcons.refresh, size: 18),
            label: Text(l.contactAddressReset),
            style: secondary,
          ),
        ]),
      ],
    );
  }
}
