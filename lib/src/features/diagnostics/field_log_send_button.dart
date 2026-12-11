import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/shared/confirm_dialog.dart';
import 'package:mosh/src/features/diagnostics/app_log.dart';

import 'field_log_upload.dart';

/// Sends the scrubbed field log to the developers once the user confirms
/// what goes. Absent in a build that cannot send. Works without a running
/// runtime, so the failed-launch screen offers it too.
class FieldLogSendButton extends ConsumerStatefulWidget {
  const FieldLogSendButton({super.key});

  @override
  ConsumerState<FieldLogSendButton> createState() => _FieldLogSendButtonState();
}

class _FieldLogSendButtonState extends ConsumerState<FieldLogSendButton> {
  String? _outcome;
  bool _sending = false;

  @override
  Widget build(BuildContext context) {
    final deliver = ref.watch(fieldLogDeliveryProvider);
    if (deliver == null) return const SizedBox.shrink();
    final l = AppLocalizations.of(context)!;
    final outcome = _outcome;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        TextButton.icon(
          icon: const Icon(MoshIcons.send),
          label: Text(l.fieldLogSendToDevelopers),
          onPressed: _sending ? null : () => _send(context, l, deliver),
        ),
        if (outcome != null)
          Text(outcome, style: Theme.of(context).textTheme.bodySmall),
      ],
    );
  }

  Future<void> _send(
    BuildContext context,
    AppLocalizations l,
    FieldLogDelivery deliver,
  ) async {
    setState(() {
      _outcome = null;
      _sending = true;
    });
    final confirmed = await showConfirmDialog(
      context: context,
      title: l.fieldLogSendConfirmTitle,
      body: l.fieldLogSendConfirmBody,
      confirmLabel: l.fieldLogSendConfirm,
      cancelLabel: l.dialogCancel,
      destructive: false,
    );
    String? outcome;
    if (confirmed) {
      try {
        outcome = await deliver() ? l.fieldLogSent : l.fieldLogEmpty;
      } catch (error) {
        appLog(AppLogLevel.warn, 'field log not sent: ${error.runtimeType}');
        outcome = l.fieldLogSendFailed;
      }
    }
    if (mounted) {
      setState(() {
        _outcome = outcome;
        _sending = false;
      });
    }
  }
}
