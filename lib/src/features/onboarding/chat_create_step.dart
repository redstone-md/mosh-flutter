import 'package:flutter/material.dart';
import 'package:mosh/src/app/mosh_spinner.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/contact/contact_address_card.dart';
import 'package:mosh/src/features/contact/contact_qr_scan.dart';
import 'package:mosh/src/features/shared/inline_error.dart';
import 'package:mosh/src/features/shared/toasts/toaster.dart';
import 'package:mosh/src/features/onboarding/pending_invitation_card.dart';
import 'package:mosh/src/features/shared/confirm_dialog.dart';
import 'package:mosh/src/features/shared/conversation_action_error.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart'
    show InviteCreated;
import 'package:mosh/src/state/pending_invites_provider.dart';
import 'package:mosh/src/state/session_providers.dart';

class ChatCreateStep extends ConsumerStatefulWidget {
  const ChatCreateStep({super.key, required this.onOpened});

  final ValueChanged<String> onOpened;

  @override
  ConsumerState<ChatCreateStep> createState() => _ChatCreateStepState();
}

class _ChatCreateStepState extends ConsumerState<ChatCreateStep> {
  bool _busy = false;
  bool _creating = false;
  ConversationActionError? _error;

  void _reportError(Object error) {
    if (mounted) setState(() => _error = ConversationActionError.of(error));
  }

  Future<void> _run(Future<void> Function() action,
      {bool creating = false}) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _creating = creating;
      _error = null;
    });
    try {
      await action();
    } catch (error) {
      _reportError(error);
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _creating = false;
        });
      }
    }
  }

  Future<void> _create() {
    final flow = ref.read(inviteFlowProvider.notifier);
    return _run(() async {
      await flow.create();
    }, creating: true);
  }

  Future<void> _replace(String sessionId) {
    final invitations = ref.read(pendingInvitesProvider.notifier);
    return _run(() async {
      await invitations.replace(sessionId);
    });
  }

  Future<void> _delete(String sessionId) async {
    if (_busy) return;
    final l = AppLocalizations.of(context)!;
    final invitations = ref.read(pendingInvitesProvider.notifier);
    final toaster = context.toaster;
    final confirmed = await showConfirmDialog(
      context: context,
      title: l.deleteInvitationTitle,
      body: l.deleteInvitationBody,
      cancelLabel: l.dialogCancel,
      confirmLabel: l.deleteInvitation,
    );
    if (confirmed && mounted) {
      await _run(() async {
        if (!await invitations.delete(sessionId)) {
          toaster.show(l.invitationAlreadyUsed);
        }
      });
    }
  }

  Future<void> _open(String sessionId) {
    final invitations = ref.read(pendingInvitesProvider.notifier);
    final onOpened = widget.onOpened;
    return _run(() async {
      await invitations.open(sessionId);
      if (mounted) onOpened(sessionId);
    });
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final pending = ref.watch(pendingInvitesProvider);
    final invites = pending.value ?? const [];
    final error = _error ??
        switch (pending.error) {
          final error? => ConversationActionError.of(error),
          _ => null,
        };
    // The lasting address leads; one-time invitations follow it.
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const ContactAddressCard(),
        const SizedBox(height: 24),
        _createButton(l, hasInvites: invites.isNotEmpty),
        if (error != null) ...[
          const SizedBox(height: 12),
          InlineError(message: error.describe(l)),
        ],
        if (pending.isLoading && !pending.hasValue) ...[
          const SizedBox(height: 20),
          const LinearProgressIndicator(),
        ],
        if (pending.hasError)
          TextButton(
              onPressed: _busy
                  ? null
                  : () =>
                      _run(ref.read(pendingInvitesProvider.notifier).refresh),
              child: Text(l.sessionsRetry)),
        const SizedBox(height: 12),
        const ContactQrScan(),
        if (invites.isNotEmpty) ..._savedInvitations(l, invites),
      ],
    );
  }

  Widget _createButton(AppLocalizations l, {required bool hasInvites}) =>
      MoshLoading(
        loading: _creating,
        child: FilledButton.icon(
          // Opening a saved invitation also keeps this button off.
          onPressed: _busy && !_creating ? null : _create,
          icon: _creating ? const MoshSpinner() : const Icon(MoshIcons.link),
          label: Text(hasInvites ? l.createNewInvitation : l.onboardChatCreate),
        ),
      );

  List<Widget> _savedInvitations(
          AppLocalizations l, List<InviteCreated> invites) =>
      [
        const SizedBox(height: 20),
        Text(l.pendingInvitations,
            style: Theme.of(context).textTheme.titleSmall),
        for (final invite in invites) ...[
          const SizedBox(height: 12),
          PendingInvitationCard(
              key: ValueKey(invite.sessionId),
              invite: invite,
              busy: _busy,
              onError: _reportError,
              onReplace: () => _replace(invite.sessionId),
              onOpen: () => _open(invite.sessionId),
              onDelete: () => _delete(invite.sessionId)),
        ],
      ];
}
