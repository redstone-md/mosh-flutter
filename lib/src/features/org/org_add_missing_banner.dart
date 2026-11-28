import 'package:flutter/material.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/shared/mosh_notice.dart';

/// The Add members kind of the Banner card. [title] says how many roster
/// members are missing from the group; [busy] gates the Add button; [onAdd]
/// fires the invite; [addLabel] is "Add to group".
class OrgAddMissingBanner extends StatelessWidget {
  const OrgAddMissingBanner({
    super.key,
    required this.title,
    required this.busy,
    required this.onAdd,
    required this.addLabel,
  });

  final String title;
  final bool busy;
  final VoidCallback onAdd;
  final String addLabel;

  @override
  Widget build(BuildContext context) => MoshNotice(
        tone: MoshNoticeTone.neutral,
        icon: MoshIcons.group,
        title: title,
        actionLabel: addLabel,
        onAction: onAdd,
        busy: busy,
      );
}
