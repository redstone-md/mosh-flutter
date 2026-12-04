import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/shared/conversation_action_error.dart';
import 'package:mosh/src/features/shared/toasts/toaster.dart';
import 'package:mosh/src/state/pending_invites_provider.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/state/chat_names_provider.dart';
import 'package:mosh/src/features/conversation/rename_chat_dialog.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/state/anonymity_providers.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;
import 'package:mosh/src/state/session_providers.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport/tor/status.dart'
    show TorPhase;
import 'package:mosh/src/features/conversation/conversation_chrome.dart';
import 'package:mosh/src/features/conversation/conversation_app_bar.dart';
import 'package:mosh/src/features/conversation/conversation_exit.dart'
    show ConversationExit;
import 'package:mosh/src/features/conversation/conversation_header_title.dart';
import 'package:mosh/src/features/conversation/conversation_helpers.dart'
    show kChatHeaderHeight;
import 'package:mosh/src/features/conversation/dm_state.dart';
import 'package:mosh/src/features/conversation/peer_label.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart'
    show SessionSnapshot;

class DmScreenHeader extends ConsumerStatefulWidget
    implements PreferredSizeWidget {
  const DmScreenHeader({
    super.key,
    required this.chrome,
    required this.sessionId,
    required this.onStartCall,
    this.onStartVideoCall,
  });

  final String sessionId;
  final VoidCallback onStartCall;
  final VoidCallback? onStartVideoCall;

  final ConversationChrome chrome;

  @override
  Size get preferredSize => const Size.fromHeight(kChatHeaderHeight);

  @override
  ConsumerState<DmScreenHeader> createState() => _DmScreenHeaderState();
}

class _DmScreenHeaderState extends ConsumerState<DmScreenHeader> {
  bool _busy = false;

  @override
  void didUpdateWidget(covariant DmScreenHeader oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.sessionId != widget.sessionId) _busy = false;
  }

  Future<void> _run(Future<void> Function() action) async {
    if (_busy) return;
    final sessionId = widget.sessionId;
    final report = actionErrorReporter(context);
    setState(() => _busy = true);
    try {
      await action();
    } catch (error) {
      report(error);
    } finally {
      if (mounted && widget.sessionId == sessionId) {
        setState(() => _busy = false);
      }
    }
  }

  Future<void> _copy(String uri) {
    final toaster = context.toaster;
    final copied = AppLocalizations.of(context)!.onboardCopied;
    return _run(() async {
      await Clipboard.setData(ClipboardData(text: uri));
      toaster.show(copied, kind: ToastKind.success);
    });
  }

  Future<void> _replace() {
    final sessionId = widget.sessionId;
    final invitations = ref.read(pendingInvitesProvider.notifier);
    return _run(() async {
      await invitations.replace(sessionId);
    });
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final async = ref.watch(activeSessionProvider(widget.sessionId));
    final s = async.value;
    // What the runtime has proven about the contact, in one line.
    final status = s == null ? '' : _headerLine(l, s);
    final target = DmTarget(widget.sessionId);
    final original = s == null ? widget.sessionId : peerLabel(l, s);
    final personal = ref.watch(personalChatNameProvider(target.ref));
    final name = chatDisplayName(original, personal);
    return ConversationAppBar(
      chrome: widget.chrome,
      avatarName: name,
      plusIdentity: target.key,
      title: ConversationHeaderTitle(
        name: name,
        subtitle: status,
        onOpenDetails: widget.chrome.onOpenPeerStatus,
      ),
      leaveMenuLabel: l.deleteChatConfirm,
      leaveMenuIcon: MoshIcons.delete,
      menuActions: [
        ..._invitationActions(s, l),
        _renameAction(l, target, name, original, personal),
        if (s != null && s.peerAccountId != null) _trustAction(l, s),
        // Block needs a counterpart: a chat nobody joined has none.
        if (s?.peerAccountId != null)
          ChatHeaderMenuAction(
              label: l.contactRequestBlock,
              icon: MoshIcons.shieldWarning,
              danger: true,
              onSelect: () =>
                  widget.chrome.onRequestExit(ConversationExit.block)),
      ],
      primaryAction: ChatHeaderMenuAction(
          label: l.callStart,
          icon: MoshIcons.call,
          onSelect: widget.onStartCall),
      secondaryActions: [
        if (widget.onStartVideoCall case final startVideo?)
          ChatHeaderMenuAction(
              label: l.callStartVideo,
              icon: MoshIcons.video,
              onSelect: startVideo),
      ],
    );
  }

  /// The path the chat really takes. It is anonymous unless the contact is
  /// trusted and "always anonymous" is off.
  String _headerLine(AppLocalizations l, SessionSnapshot s) {
    final always = ref.watch(alwaysAnonymousProvider).value ?? false;
    final tor = ref.watch(torStatusProvider).value;
    return dmHeaderLine(l, s.state, s.transport,
        anonymous: always || !s.trusted,
        torFailed: tor?.phase == TorPhase.failed);
  }

  /// Gives the contact the direct path, or takes it back.
  ChatHeaderMenuAction _trustAction(AppLocalizations l, SessionSnapshot s) {
    final sessionId = widget.sessionId;
    final bridge = ref.read(bridgeFacadeProvider);
    // The chat may be closed by the time the answer comes.
    final container = ProviderScope.containerOf(context, listen: false);
    return ChatHeaderMenuAction(
        label: s.trusted ? l.chatUntrustContact : l.chatTrustContact,
        icon: s.trusted ? MoshIcons.shieldWarning : MoshIcons.shield,
        disabled: _busy,
        onSelect: () => _run(() async {
              await bridge.setContactTrusted(
                  sessionId: sessionId, trusted: !s.trusted);
              container.invalidate(activeSessionProvider(sessionId));
            }));
  }

  List<ChatHeaderMenuAction> _invitationActions(
      SessionSnapshot? session, AppLocalizations l) {
    if (session
        case SessionSnapshot(inviteAvailable: true, inviteUri: final uri?)) {
      return [
        ChatHeaderMenuAction(
            label: l.onboardCopyLink,
            icon: MoshIcons.copy,
            disabled: _busy,
            onSelect: () => _copy(uri)),
        ChatHeaderMenuAction(
            label: l.onboardChatRecreate,
            icon: MoshIcons.refresh,
            disabled: _busy,
            onSelect: _replace),
      ];
    }
    return const [];
  }

  ChatHeaderMenuAction _renameAction(AppLocalizations l, DmTarget target,
          String name, String original, String? personal) =>
      ChatHeaderMenuAction(
          label: l.chatRename,
          icon: MoshIcons.edit,
          disabled: !ref.watch(personalChatRenameAvailableProvider),
          onSelect: () => showRenameChatDialog(context, target,
              name: name,
              originalName: original,
              hasPersonalName: personal != null));
}
