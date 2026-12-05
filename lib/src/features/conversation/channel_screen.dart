import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/state/channel_group_providers.dart';
import 'package:mosh/src/state/chat_names_provider.dart';
import 'package:mosh/src/features/conversation/rename_chat_dialog.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/conversation_app_bar.dart';
import 'package:mosh/src/features/conversation/conversation_header_title.dart';
import 'package:mosh/src/features/conversation/conversation_screen.dart';
import 'package:mosh/src/gateway/conversation_target.dart'
    show ChannelTarget, ConversationKind;

class ChannelScreen extends ConsumerWidget {
  const ChannelScreen({super.key, required this.name});

  /// The channel name, which is also its identity.
  final String name;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final target = ChannelTarget(name);
    final personal = ref.watch(personalChatNameProvider(target.ref));
    final title = chatDisplayName('#$name', personal);
    final l = AppLocalizations.of(context)!;
    // Unknown until the first poll: the line then claims nothing either way.
    final anonymous = ref.watch(channelSnapshotProvider(name)).value?.anonymous;
    return ConversationScreen(
      target: ChannelTarget(name),
      header: (context, chrome) => ConversationAppBar(
        chrome: chrome,
        kind: ConversationKind.channel,
        avatarName: title,
        title: ConversationHeaderTitle(
            name: title,
            onOpenDetails: chrome.onOpenPeerStatus,
            subtitle: channelHeaderLine(l, anonymous: anonymous),
            // A phone too narrow for the line still learns who sees the IP;
            // the channel's notice and details say it is not encrypted.
            urgentSubtitle:
                anonymous == false ? l.transportDirectExposedToMembers : null),
        leaveMenuLabel: AppLocalizations.of(context)!.channelLeaveLabel,
        leaveMenuIcon: MoshIcons.leave,
        menuActions: [
          ChatHeaderMenuAction(
              label: AppLocalizations.of(context)!.chatRename,
              icon: MoshIcons.edit,
              disabled: !ref.watch(personalChatRenameAvailableProvider),
              onSelect: () => showRenameChatDialog(context, target,
                  name: title,
                  originalName: '#$name',
                  hasPersonalName: personal != null))
        ],
      ),
    );
  }
}

/// The line under a channel's name. A public channel cannot tell a
/// stranger from a friend, so on direct connections everyone in it sees
/// the user's IP; "always anonymous" takes it off them (ADR 0059). Null
/// [anonymous] is a channel the core has not described yet.
String channelHeaderLine(AppLocalizations l, {required bool? anonymous}) =>
    anonymous == false
        ? '${l.channelHeaderLine}, ${l.transportDirectExposedToMembers}'
        : l.channelHeaderLine;
