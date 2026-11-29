import 'package:flutter/material.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_menu_item.dart';
import 'package:mosh/src/app/mosh_theme.dart'
    show MoshColors, moshTonalIconButtonStyle;

/// One action of the chat header: an immutable value with a `label`, an
/// `icon`, an `onSelect` callback, and optional `disabled`, `danger` and
/// `active` flags. It is an item of the chat menu, or a button of the bar
/// where the bar has room for it. `danger` renders a menu item in the theme
/// error color; `active` stands the bar's button on a plate while what the
/// action opened is open.
@immutable
class ChatHeaderMenuAction {
  const ChatHeaderMenuAction({
    required this.label,
    required this.icon,
    required this.onSelect,
    this.disabled = false,
    this.danger = false,
    this.active = false,
  });

  final String label;
  final IconData icon;
  final VoidCallback onSelect;
  final bool disabled;
  final bool danger;
  final bool active;
}

/// Shared action menu on desktop and mobile.
class ChatHeaderMenu extends StatefulWidget {
  const ChatHeaderMenu({
    super.key,
    required this.actions,
    required this.l,
  });

  final List<ChatHeaderMenuAction> actions;
  final AppLocalizations l;

  @override
  State<ChatHeaderMenu> createState() => _ChatHeaderMenuState();
}

class _ChatHeaderMenuState extends State<ChatHeaderMenu> {
  final _focus = FocusNode();

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return MenuAnchor(
      childFocusNode: _focus,
      consumeOutsideTap: true,
      clipBehavior: Clip.antiAlias,
      alignmentOffset: const Offset(0, 6),
      style: MenuStyle(
        alignment: AlignmentDirectional.bottomEnd,
        maximumSize: WidgetStatePropertyAll(
            Size(360, MediaQuery.sizeOf(context).height * 0.6)),
      ),
      menuChildren: MoshMenuItem.rows([
        for (final action in widget.actions)
          MoshMenuItem(
            label: action.label,
            icon: action.icon,
            danger: action.danger,
            onPressed: action.disabled ? null : action.onSelect,
          ),
      ]),
      builder: (context, controller, _) => IconButton(
        focusNode: _focus,
        icon: const Icon(MoshIcons.more),
        tooltip: widget.l.chatMoreActions,
        // The button that opened what is under the bar stands on a plate.
        style: controller.isOpen
            ? moshTonalIconButtonStyle(MoshColors.of(context))
            : null,
        onPressed: widget.actions.isEmpty
            ? null
            : () => controller.isOpen ? controller.close() : controller.open(),
      ),
    );
  }
}
