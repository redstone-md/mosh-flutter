import 'package:flutter/material.dart';
import 'package:mosh/src/app/mosh_icons.dart';

import 'mosh_dimensions.dart';
import 'mosh_menu_item.dart';
import 'mosh_shapes.dart';
import 'mosh_theme.dart';

/// Opens the Sheet card on a phone: the handle, the [title] with the way out,
/// then the rows [items] builds, a step wider apart than a menu's. A row calls
/// `choose` to close the sheet with its value; dismissing it resolves null.
Future<T?> showMoshSheet<T>(
  BuildContext context, {
  required String title,
  required List<MoshMenuItem> Function(void Function(T value) choose) items,
}) =>
    showModalBottomSheet<T>(
      context: context,
      routeSettings: RouteSettings(name: ModalRoute.of(context)?.settings.name),
      useSafeArea: true,
      isScrollControlled: true,
      builder: (context) => ConstrainedBox(
        constraints:
            BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.75),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(
              MoshSpace.s3, MoshSpace.s3, MoshSpace.s3, MoshSpace.s6),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Container(
              width: MoshSpace.s8,
              height: MoshSpace.s1,
              margin: const EdgeInsets.only(bottom: MoshSpace.s2),
              decoration: ShapeDecoration(
                  color: MoshColors.of(context).outline,
                  shape: MoshShapes.pill),
            ),
            Row(children: [
              Expanded(
                  child: Padding(
                      padding:
                          const EdgeInsetsDirectional.only(start: MoshSpace.s3),
                      child: Text(title,
                          style: Theme.of(context).textTheme.titleMedium))),
              IconButton(
                  tooltip: MaterialLocalizations.of(context).closeButtonTooltip,
                  onPressed: () => Navigator.of(context).pop(),
                  icon: const Icon(MoshIcons.close)),
            ]),
            const SizedBox(height: MoshSpace.s2),
            Flexible(
                child: ListView(
                    shrinkWrap: true,
                    children: MoshMenuItem.rows(
                        items((value) => Navigator.of(context).pop(value)),
                        gap: MoshSpace.s2))),
          ]),
        ),
      ),
    );
