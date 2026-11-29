import 'dart:async' show Timer;
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/conversation/rename_chat_dialog.dart';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show Clipboard, ClipboardData;
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/gateway/conversation_target.dart'
    show ConversationKind, GroupTarget;
import 'package:mosh/src/rust/private_group_runtime.dart';
import 'package:mosh/src/state/channel_group_providers.dart';
import 'package:mosh/src/features/conversation/conversation_chrome.dart';
import 'package:mosh/src/features/conversation/conversation_app_bar.dart';
import 'package:mosh/src/features/conversation/conversation_header_title.dart';
import 'package:mosh/src/features/conversation/conversation_helpers.dart'
    show kChatHeaderHeight;

class GroupScreenHeader extends ConsumerStatefulWidget
    implements PreferredSizeWidget {
  const GroupScreenHeader({
    super.key,
    required this.chrome,
    required this.groupId,
  });

  final String groupId;

  final ConversationChrome chrome;

  @override
  Size get preferredSize => const Size.fromHeight(kChatHeaderHeight);

  @override
  ConsumerState<GroupScreenHeader> createState() => _GroupScreenHeaderState();
}

class _GroupScreenHeaderState extends ConsumerState<GroupScreenHeader> {
  // Copy-invite ephemeral state; reverts after 1600ms. No inviteUri-change
  // reset is needed (GroupScreen -- and therefore this header -- remounts
  // per groupId, so state resets on cross-group nav).
  bool _inviteCopied = false;
  Timer? _inviteCopyTimer;

  @override
  void dispose() {
    _inviteCopyTimer?.cancel();
    super.dispose();
  }

  Future<void> _copyInvite(String? inviteUri) async {
    if (inviteUri == null) return;
    await Clipboard.setData(ClipboardData(text: inviteUri));
    if (!mounted) return;
    setState(() => _inviteCopied = true);
    _inviteCopyTimer?.cancel();
    _inviteCopyTimer = Timer(const Duration(milliseconds: 1600), () {
      if (!mounted) return;
      setState(() => _inviteCopied = false);
    });
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final async = ref.watch(groupSnapshotProvider(widget.groupId));
    final group = async.value;
    return ConversationAppBar(
      chrome: widget.chrome,
      kind: ConversationKind.group,
      avatarName: group?.label ?? l.groupUntitled,
      title: ConversationHeaderTitle(
        name: group == null ? widget.groupId : group.label ?? l.groupUntitled,
        subtitle: group == null ? '' : _groupSubtitle(group, l),
        urgentSubtitle: switch (group == null ? null : _renameNote(group, l)) {
          final note? => note[0].toUpperCase() + note.substring(1),
          null => null,
        },
        onOpenDetails: widget.chrome.onOpenPeerStatus,
      ),
      leaveMenuLabel: l.groupLeaveLabel,
      leaveMenuIcon: MoshIcons.leave,
      menuActions: [
        if (group != null && group.isAdmin && group.state == 'ready')
          ChatHeaderMenuAction(
              label: l.chatRename,
              icon: MoshIcons.edit,
              onSelect: () => showRenameChatDialog(
                  context, GroupTarget(widget.groupId),
                  name: group.label ?? l.groupUntitled,
                  originalName: group.label ?? l.groupUntitled)),
        if (group?.inviteUri != null)
          ChatHeaderMenuAction(
            label: _inviteCopied ? l.groupCopyInviteDone : l.groupCopyInvite,
            icon: _inviteCopied ? MoshIcons.check : MoshIcons.copy,
            onSelect: () => _copyInvite(group?.inviteUri),
          ),
      ],
    );
  }
}

/// The Top bar card's line for a group: the user's role, the membership and
/// the actual MLS state, then what became of a rename that has not landed.
String _groupSubtitle(GroupSnapshot group, AppLocalizations l) => [
      if (group.isAdmin) l.groupAdminBadge,
      l.membersCount(group.memberCount.toInt()),
      l.groupMlsState(group.state),
      if (_renameNote(group, l) case final note?) note,
    ].join(', ');

/// What became of a rename that has not landed; null once it has, or when
/// there was none.
String? _renameNote(GroupSnapshot group, AppLocalizations l) {
  if (group.nameStatus?.error != null) return l.chatNameRejectedLine;
  if (group.nameStatus?.pending == true) return l.chatNameWaiting;
  return null;
}
