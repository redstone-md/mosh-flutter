import 'package:flutter/material.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_shapes.dart';
import 'package:mosh/src/features/conversation/conversation_helpers.dart'
    show kChatHeaderHeight;

/// The title of the Top bar card: who the conversation is with and, under
/// the name, how it is connected. Pressing it opens the conversation's
/// details. Where the bar is too narrow for the line, it takes a second row,
/// unless enlarged text leaves the bar no height for that row. A line that
/// still does not fit gives way to [urgentSubtitle] where there is one, and
/// is cut short where there is none.
class ConversationHeaderTitle extends StatelessWidget {
  const ConversationHeaderTitle({
    super.key,
    required this.name,
    required this.subtitle,
    this.urgentSubtitle,
    this.onOpenDetails,
  });

  final String name;

  /// The line under the name; empty while nothing is known to say.
  final String subtitle;

  /// The part of [subtitle] that must be read, shown alone where the whole
  /// line would be cut: what became of a group's rename.
  final String? urgentSubtitle;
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
              LayoutBuilder(
                  builder: (context, room) => Text(
                      _fitting(context, room.maxWidth, text.bodySmall!,
                          twoRows ? 2 : 1),
                      style: text.bodySmall,
                      maxLines: twoRows ? 2 : 1,
                      overflow: TextOverflow.ellipsis)),
          ],
        ),
      ),
    );
  }

  /// [subtitle], or [urgentSubtitle] where [subtitle] does not fit [rows]
  /// rows of [width].
  String _fitting(
      BuildContext context, double width, TextStyle style, int rows) {
    final urgent = urgentSubtitle;
    if (urgent == null) return subtitle;
    final line = TextPainter(
        text: TextSpan(text: subtitle, style: style),
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
        maxLines: rows)
      ..layout(maxWidth: width);
    final cut = line.didExceedMaxLines;
    line.dispose();
    return cut ? urgent : subtitle;
  }
}
