import 'package:flutter/material.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_switch.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;
import 'package:mosh/src/rust/plus/types.dart';

class PlusMembershipStatus extends StatelessWidget {
  const PlusMembershipStatus(
      {super.key,
      required this.snapshot,
      required this.busy,
      required this.onVisibility});
  final PlusSnapshot snapshot;
  final bool busy;
  final ValueChanged<bool> onVisibility;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: MoshSpace.s4,
        children: [
          Row(spacing: MoshSpace.s2, children: [
            Icon(MoshIcons.success,
                size: MoshSpace.s5, color: MoshColors.of(context).success),
            Expanded(
                child:
                    Text(l.plusUntil(formatPlusDate(snapshot.expiresAtMs!)))),
          ]),
          MoshSwitchRow(
              title: l.plusVisibility,
              subtitle: l.plusVisibilityHint,
              value: snapshot.visible,
              onChanged: busy ? null : onVisibility),
        ]);
  }
}

String formatPlusDate(BigInt milliseconds) =>
    DateTime.fromMillisecondsSinceEpoch(milliseconds.toInt(), isUtc: true)
        .toIso8601String()
        .substring(0, 16)
        .replaceFirst('T', ' ');
