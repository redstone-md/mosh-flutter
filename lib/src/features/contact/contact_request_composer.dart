import 'dart:convert' show utf8;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/shared/confirm_dialog.dart';
import 'package:mosh/src/features/shared/conversation_action_error.dart';
import 'package:mosh/src/rust/contact_address/snapshot.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';

/// Texts a request carries before Accept, and the UTF-8 bytes of each
/// (ADR 0056, "Limits"). The runtime refuses the same in
/// `mosh-core/src/contact_address/limits.rs`.
const _textsMax = 10;
const _textBytesMax = 2000;

/// The opener's side of a request: where it stands, more texts while the
/// request may still carry them, and withdrawing it. [onDecided] runs as in
/// the owner's panel: true before a withdrawal takes the request away, false
/// when it failed.
class ContactRequestComposer extends ConsumerStatefulWidget {
  const ContactRequestComposer(
      {super.key, required this.request, required this.onDecided});

  final ContactRequestSnapshot request;
  final ValueChanged<bool> onDecided;

  @override
  ConsumerState<ContactRequestComposer> createState() =>
      _ContactRequestComposerState();
}

class _ContactRequestComposerState
    extends ConsumerState<ContactRequestComposer> {
  final _text = TextEditingController();
  ConversationActionError? _error;
  bool _sending = false;

  bool get _full => widget.request.messages.length >= _textsMax;

  /// Keeps what the user types out of the field while a text is on its way.
  late final _holdWhileSending = TextInputFormatter.withFunction(
      (previous, next) => _sending ? previous : next);

  static bool _tooLong(String draft) =>
      utf8.encode(draft.trim()).length > _textBytesMax;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  /// Sends the draft. Until the runtime answers the field takes no typing,
  /// so a text that fails returns to it without replacing a newer draft.
  /// The field stays focused and editable, which keeps the keyboard up.
  Future<void> _send() async {
    final body = _text.text.trim();
    if (_sending || body.isEmpty || _full || _tooLong(body)) return;
    _text.clear();
    setState(() {
      _sending = true;
      _error = null;
    });
    try {
      await ref
          .read(contactRequestsProvider.notifier)
          .write(widget.request.requestId, body);
    } catch (error) {
      if (!mounted) return;
      _text.text = body;
      setState(() => _error = ConversationActionError.of(error));
    } finally {
      if (mounted) setState(() => _sending = false);
    }
  }

  /// Withdraws the request after a confirmation. Opening the link again
  /// starts a new one.
  Future<void> _withdraw() async {
    final l = AppLocalizations.of(context)!;
    final confirmed = await showConfirmDialog(
      context: context,
      title: l.contactRequestWithdrawTitle,
      body: l.contactRequestWithdrawBody,
      confirmLabel: l.contactRequestWithdraw,
      cancelLabel: l.dialogCancel,
    );
    if (!confirmed || !mounted) return;
    widget.onDecided(true);
    try {
      await ref
          .read(contactRequestsProvider.notifier)
          .delete(widget.request.requestId);
    } catch (error) {
      widget.onDecided(false);
      if (mounted) setState(() => _error = ConversationActionError.of(error));
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final delivered = widget.request.status == ContactRequestStatus.delivered;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Text(
        _error?.describe(l) ??
            (delivered
                ? l.contactRequestDelivered
                : l.contactRequestSending(widget.request.name)),
        style: Theme.of(context).textTheme.bodySmall,
      ),
      // A request from a scanned QR: the owner compares this code with the
      // one its screen shows before it trusts the chat.
      if (widget.request.meetingCode case final code?) ...[
        const SizedBox(height: 8),
        Text(l.contactMeetingCode(code),
            style: Theme.of(context).textTheme.titleMedium),
      ],
      const SizedBox(height: 8),
      ValueListenableBuilder(
        valueListenable: _text,
        builder: (context, draft, _) {
          final tooLong = _tooLong(draft.text);
          return TextField(
            controller: _text,
            enabled: !_full,
            inputFormatters: [_holdWhileSending],
            onSubmitted: (_) => _send(),
            decoration: InputDecoration(
              hintText: _full
                  ? l.contactRequestTextsUsed(widget.request.name)
                  : l.contactRequestHint,
              hintMaxLines: 2,
              errorText: tooLong ? l.contactRequestTextTooLong : null,
              suffixIcon: IconButton(
                  tooltip: l.contactRequestHint,
                  icon: const Icon(MoshIcons.send),
                  onPressed: _full || tooLong || _sending ? null : _send),
            ),
          );
        },
      ),
      Align(
        alignment: Alignment.centerRight,
        child: TextButton(
            onPressed: _withdraw, child: Text(l.contactRequestWithdraw)),
      ),
    ]);
  }
}
