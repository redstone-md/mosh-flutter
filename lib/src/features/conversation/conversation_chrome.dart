import 'package:flutter/material.dart';

import 'package:mosh/src/features/conversation/conversation_tools.dart'
    show ConversationFilter;

@immutable
class ConversationChrome {
  const ConversationChrome({
    required this.search,
    required this.onSearch,
    required this.filter,
    required this.onFilter,
    required this.searchOpen,
    required this.onToggleSearch,
    required this.onCloseMobileSearch,
    required this.showPeerStatus,
    required this.onOpenPeerStatus,
    required this.onClosePeerStatus,
    required this.onRequestLeave,
  });

  final String search;
  final ValueChanged<String> onSearch;

  final ConversationFilter filter;
  final ValueChanged<ConversationFilter> onFilter;

  /// Whether search is open: the row under the header in a wide window,
  /// the panel in a narrow one. The header opens and closes it; the body
  /// only closes the panel.
  final bool searchOpen;
  final VoidCallback onToggleSearch;
  final VoidCallback onCloseMobileSearch;

  /// Whether the peer-status drawer is open. The header opens it; the body
  /// draws it and closes it.
  final bool showPeerStatus;
  final VoidCallback onOpenPeerStatus;
  final VoidCallback onClosePeerStatus;

  /// Asks to leave the conversation. Shows the confirm dialog first.
  final Future<void> Function() onRequestLeave;
}

/// Builds a kind's app bar. Everything its buttons need is in [chrome].
typedef ConversationHeaderBuilder = PreferredSizeWidget Function(
  BuildContext context,
  ConversationChrome chrome,
);
