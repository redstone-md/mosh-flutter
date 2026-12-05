import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/device_link/device_link_qr.dart';
import 'package:mosh/src/features/shared/conversation_action_error.dart';
import 'package:mosh/src/features/shared/mosh_dialog.dart';
import 'package:mosh/src/features/shared/mosh_dialog_route.dart';
import 'package:mosh/src/rust/api/contact_address.dart'
    show ContactMeeting, ContactMeetingStatus;
import 'package:mosh/src/state/contact_requests_provider.dart';

/// Shows [qr], the contact link with a one-time secret, for another phone's
/// camera. Once someone scans it, the dialog names them and shows the code
/// their screen shows; only a confirmed match trusts them here (MOSH-173).
/// Closing the dialog ends the secret, so a photo of the QR trusts nobody.
Future<void> showContactAddressQr(
    BuildContext context, WidgetRef ref, String qr) async {
  final requests = ref.read(contactRequestsProvider.notifier);
  await showMoshDialog<void>(
    context: context,
    barrierLabel: AppLocalizations.of(context)!.dialogClose,
    builder: (_) => _ContactAddressQrDialog(qr),
  );
  await requests.endMeeting(qr);
}

class _ContactAddressQrDialog extends ConsumerStatefulWidget {
  const _ContactAddressQrDialog(this.qr);

  final String qr;

  @override
  ConsumerState<_ContactAddressQrDialog> createState() =>
      _ContactAddressQrDialogState();
}

class _ContactAddressQrDialogState
    extends ConsumerState<_ContactAddressQrDialog> {
  bool _busy = false;
  ConversationActionError? _error;

  Future<void> _confirm() async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await ref
          .read(contactRequestsProvider.notifier)
          .confirmMeeting(widget.qr);
      if (mounted) Navigator.of(context).pop();
    } catch (error) {
      if (mounted) {
        setState(() {
          _busy = false;
          _error = ConversationActionError.of(error);
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final meeting = ref.watch(contactMeetingProvider(widget.qr)).value;
    final scanned = meeting?.status == ContactMeetingStatus.scanned;
    return MoshDialog(
      title: l.contactAddressQrTitle,
      closeLabel: l.dialogClose,
      content: _content(context, l, meeting),
      actions: [
        if (scanned) ...[
          TextButton(
              onPressed: _busy ? null : () => Navigator.of(context).pop(),
              child: Text(l.contactMeetingDecline)),
          FilledButton(
              onPressed: _busy ? null : _confirm,
              child: Text(l.contactMeetingConfirm)),
        ],
      ],
    );
  }

  Widget _content(
      BuildContext context, AppLocalizations l, ContactMeeting? meeting) {
    final theme = Theme.of(context);
    return switch (meeting?.status) {
      ContactMeetingStatus.scanned => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 12,
          children: [
            Text(l.contactMeetingScanned(meeting?.name ?? '')),
            Text(meeting?.code ?? '',
                textAlign: TextAlign.center,
                style: theme.textTheme.headlineMedium),
            if (_error case final error?)
              Text(error.describe(l),
                  style: TextStyle(color: theme.colorScheme.error)),
          ],
        ),
      ContactMeetingStatus.spoiled => Text(l.contactMeetingSpoiled),
      ContactMeetingStatus.ended => Text(l.contactMeetingEnded),
      _ => DeviceLinkQr(uri: widget.qr, label: l.contactAddressQrTitle),
    };
  }
}
