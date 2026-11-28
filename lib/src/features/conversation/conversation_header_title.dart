import 'package:flutter/material.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_shapes.dart';
import 'package:mosh/src/features/conversation/conversation_helpers.dart'
    show kChatHeaderHeight;

/// The title of the Top bar card: who the conversation is with and, under
/// the name, how it is connected. Pressing it opens the conversation's
/// details. Where the bar is too narrow for the line, it takes a second row
/// before it is cut short, unless enlarged text leaves the bar no height
/// for that row.
class ConversationHeaderTitle extends StatelessWidget {
  const ConversationHeaderTitle({
    super.key,
    required this.name,
    required this.subtitle,
    this.onOpenDetails,
  });

  final String name;

  /// The line under the name; empty while nothing is known to say.
  final String subtitle;
  final VoidCallback? onOpenDetails;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final scaler = MediaQuery.textScalerOf(context);
    double row(TextStyle style) =>
        scaler.scale(style.fontSize!) * style.height!;
    final twoRows =
        row(text.titleMedium!) + 2 * row(text.bodySmall!) <= kChatHeaderHeight;
    return Tooltip(
      message: AppLocalizations.of(context)!.chatDetailsTitle,
      child: InkWell(
        key: const ValueKey('conversation-header-details'),
        borderRadius: MoshShapes.control,
        onTap: onOpenDetails,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(name,
                style: text.titleMedium,
                maxLines: 1,
                overflow: TextOverflow.ellipsis),
            if (subtitle.isNotEmpty)
              Text(subtitle,
                  style: text.bodySmall,
                  maxLines: twoRows ? 2 : 1,
                  overflow: TextOverflow.ellipsis),
          ],
        ),
      ),
    );
  }
}
