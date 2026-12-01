import 'package:flutter/material.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_segmented.dart';
import 'package:mosh/src/features/conversation/conversation_search_box.dart';
import 'package:mosh/src/features/conversation/conversation_snapshot.dart';

export 'package:mosh/src/features/conversation/conversation_search_box.dart';
export 'package:mosh/src/features/conversation/mobile_conversation_search.dart';

/// What the filter keeps: every message, or only the ones with a file.
enum ConversationFilter { all, attachments }

/// Whether the window is narrow enough for the mobile chat layout. Below
/// this width the search row moves into the header and opens as a panel.
bool isMobileBreakpoint(BuildContext context) =>
    isPhoneWidth(MediaQuery.sizeOf(context).width);

/// Whether a window [width] wide is laid out as a phone.
bool isPhoneWidth(double width) => width <= kMobileBreakpoint;

/// The widest window that is laid out as a phone.
const double kMobileBreakpoint = 580;

/// Keeps the messages the search box and the filter leave visible: a
/// message survives when the filter is not "attachments" or it carries one,
/// and when the query is empty or appears in its searchable text.
///
/// Callers filter BEFORE grouping, so the 5-minute grouping window is worked
/// out across the rows the user actually sees. Returns a new list.
List<ConversationMessage> filterConversationMessages(
  List<ConversationMessage> messages,
  String search,
  ConversationFilter filter,
) {
  final query = search.trim().toLowerCase();
  return messages.where((message) {
    if (filter == ConversationFilter.attachments &&
        message.attachment == null) {
      return false;
    }
    if (query.isEmpty) return true;
    return messageSearchText(message).contains(query);
  }).toList(growable: false);
}

/// What the search box matches against: the sender name, the text, and the
/// attachment's file name and type. The fingerprint is deliberately left
/// out.
String messageSearchText(ConversationMessage message) {
  final pieces = <String?>[
    message.fromDevice,
    message.body,
    message.attachment?.fileName,
    message.attachment?.mime,
  ].where((piece) => piece != null && piece.isNotEmpty);
  return pieces.join(' ').toLowerCase();
}

/// The Conversation search card on the desktop: the search field and the
/// All/Files segments beside it.
class ConversationTools extends StatelessWidget {
  const ConversationTools({
    super.key,
    required this.search,
    required this.filter,
    required this.onSearch,
    required this.onFilter,
    required this.l,
  });

  final String search;
  final ConversationFilter filter;
  final ValueChanged<String> onSearch;
  final ValueChanged<ConversationFilter> onFilter;
  final AppLocalizations l;

  @override
  Widget build(BuildContext context) {
    final files = filter == ConversationFilter.attachments;
    return Padding(
      padding: conversationToolsPadding(compact: false),
      child: Row(
        spacing: MoshSpace.s2,
        children: [
          Expanded(
            child: ConversationSearchBox(
              search: search,
              onSearch: onSearch,
              hint: files
                  ? l.chatSearchFilesPlaceholder
                  : l.chatSearchPlaceholder,
            ),
          ),
          MoshSegmented<ConversationFilter>(
            semanticLabel: l.chatFilterAttachments,
            segments: [
              MoshSegment(ConversationFilter.all, l.chatFilterAll),
              MoshSegment(
                  ConversationFilter.attachments, l.chatFilterAttachments,
                  icon: MoshIcons.attach),
            ],
            selected: filter,
            onChanged: onFilter,
          ),
        ],
      ),
    );
  }
}
