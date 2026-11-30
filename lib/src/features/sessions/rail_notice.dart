import 'package:flutter/material.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;

/// The List notice card: what the chat list says in place of its rows. An
/// empty list says what will appear and what to do next. When loading
/// [failed] the title is in the error colour, [detail] words the reason
/// when one is known, and [onAction] under [actionLabel] offers to try again.
class RailNotice extends StatelessWidget {
  const RailNotice({
    super.key,
    required this.title,
    this.detail,
    this.failed = false,
    this.actionLabel,
    this.onAction,
  });

  final String title;
  final String? detail;
  final bool failed;
  final String? actionLabel;
  final VoidCallback? onAction;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final colors = MoshColors.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(
          vertical: MoshSpace.s6, horizontal: MoshSpace.s4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: MoshSpace.s1,
        children: [
          // One live region, so a screen reader announces a failure and
          // what follows from it together.
          Semantics(
            liveRegion: failed,
            container: true,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: MoshSpace.s1,
              children: [
                Text(title,
                    style: text.titleSmall!.copyWith(
                        color: failed ? colors.error : colors.onSurface)),
                if (detail case final detail?)
                  Text(detail,
                      style: text.bodySmall!
                          .copyWith(color: colors.onSurfaceVariant)),
              ],
            ),
          ),
          if (actionLabel case final label?)
            OutlinedButton(onPressed: onAction, child: Text(label)),
        ],
      ),
    );
  }
}

/// A notice's words: its title and, when there is one, the line under it.
typedef RailNoticeText = ({String title, String? detail});

/// What the full chat list says in place of its rows, or null when it says
/// nothing. With no chats and nothing else in the list ([otherContent]: a
/// status, an invitation or an organization) it says what will appear. When
/// none of its [chats] is [shown], it says that nothing passes the search,
/// or with no search the filter by kind. The collapsed strip ([compact]) has
/// no room for words: its New button is the empty list's only action.
RailNoticeText? railListNotice(
  AppLocalizations l, {
  required bool compact,
  required bool otherContent,
  required int chats,
  required int shown,
  required String query,
}) {
  if (compact) return null;
  if (chats == 0) {
    return otherContent
        ? null
        : (title: l.chatListNoChatsTitle, detail: l.chatListNoChatsBody);
  }
  if (shown > 0) return null;
  final search = query.trim();
  return search.isEmpty
      ? (title: l.chatListEmpty, detail: null)
      : (title: l.chatListNoResults(search), detail: l.chatListNoResultsBody);
}
