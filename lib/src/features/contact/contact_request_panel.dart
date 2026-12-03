import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;
import 'package:mosh/src/features/shared/confirm_dialog.dart';
import 'package:mosh/src/features/shared/conversation_action_error.dart';
import 'package:mosh/src/features/shared/mosh_notice.dart';
import 'package:mosh/src/rust/contact_address/snapshot.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';

/// The owner's decision on a message request, in place of the composer:
/// Accept until it is pressed, Delete and Block until the chat exists.
/// [onDecided] runs with true before Delete or Block takes the request away,
/// so the screen knows the request did not become a chat, and with false
/// when the decision failed and the request stays.
class ContactRequestPanel extends ConsumerStatefulWidget {
  const ContactRequestPanel(
      {super.key, required this.request, required this.onDecided});

  final ContactRequestSnapshot request;
  final ValueChanged<bool> onDecided;

  @override
  ConsumerState<ContactRequestPanel> createState() =>
      _ContactRequestPanelState();
}

class _ContactRequestPanelState extends ConsumerState<ContactRequestPanel> {
  bool _busy = false;
  ConversationActionError? _error;

  /// Runs [action]; a [deciding] one tells the screen first, since the
  /// request leaves before the action returns, and takes it back on failure.
  Future<void> _run(
      Future<void> Function(ContactRequestsNotifier requests) action,
      {bool deciding = false}) async {
    if (deciding) widget.onDecided(true);
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await action(ref.read(contactRequestsProvider.notifier));
    } catch (error) {
      if (deciding) widget.onDecided(false);
      if (mounted) setState(() => _error = ConversationActionError.of(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _accept() =>
      _run((requests) => requests.accept(widget.request.requestId));

  void _delete() =>
      _run((requests) => requests.delete(widget.request.requestId),
          deciding: true);

  Future<void> _block() async {
    final l = AppLocalizations.of(context)!;
    final name = widget.request.name;
    final confirmed = await showConfirmDialog(
      context: context,
      title: l.contactRequestBlockTitle(name),
      body: l.contactRequestBlockBody(name),
      confirmLabel: l.contactRequestBlock,
      cancelLabel: l.dialogCancel,
    );
    if (!confirmed || !mounted) return;
    await _run((requests) => requests.block(widget.request.requestId),
        deciding: true);
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final name = widget.request.name;
    final accepting = widget.request.status == ContactRequestStatus.accepting;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      MoshNotice(
          tone: _error != null
              ? MoshNoticeTone.error
              : accepting
                  ? MoshNoticeTone.secure
                  : MoshNoticeTone.neutral,
          icon: MoshIcons.chat,
          detail: _error?.describe(l) ??
              (accepting
                  ? l.contactRequestAccepting(name)
                  : l.contactRequestIncoming(name)),
          inline: true),
      const SizedBox(height: MoshSpace.s3),
      Wrap(
        alignment: WrapAlignment.end,
        spacing: MoshSpace.s2,
        runSpacing: MoshSpace.s2,
        children: [
          OutlinedButton(
              onPressed: _busy ? null : _block,
              style: OutlinedButton.styleFrom(
                  foregroundColor: MoshColors.of(context).error),
              child: Text(l.contactRequestBlock)),
          OutlinedButton(
              onPressed: _busy ? null : _delete,
              child: Text(l.contactRequestDelete)),
          if (!accepting)
            FilledButton(
                onPressed: _busy ? null : _accept,
                child: Text(l.contactRequestAccept)),
        ],
      ),
    ]);
  }
}
