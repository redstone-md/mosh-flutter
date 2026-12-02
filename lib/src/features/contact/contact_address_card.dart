import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/shared/conversation_action_error.dart';
import 'package:mosh/src/features/shared/mosh_notice.dart';
import 'package:mosh/src/features/shared/toasts/toaster.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';

/// "My address": the lasting link anyone can open to send a message
/// request. Its failures stay on the card, so one-time invitations beside it
/// keep working when the address is unavailable.
class ContactAddressCard extends ConsumerWidget {
  const ContactAddressCard({super.key});

  Future<void> _copy(BuildContext context, String link) async {
    final toaster = context.toaster;
    final copied = AppLocalizations.of(context)!.messageCopied;
    await Clipboard.setData(ClipboardData(text: link));
    toaster.show(copied, kind: ToastKind.success);
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context)!;
    return switch (ref.watch(contactAddressProvider)) {
      AsyncData(value: final link) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            MoshNotice(
              tone: MoshNoticeTone.neutral,
              icon: MoshIcons.link,
              title: l.contactAddressTitle,
              detail: l.contactAddressDetail,
              inline: true,
            ),
            const SizedBox(height: 8),
            SelectableText(link,
                style: Theme.of(context).textTheme.bodySmall, maxLines: 3),
            const SizedBox(height: 8),
            OutlinedButton.icon(
              onPressed: () => _copy(context, link),
              icon: const Icon(MoshIcons.copy),
              label: Text(l.contactAddressCopy),
            ),
          ],
        ),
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
}
