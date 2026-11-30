import 'package:mosh/src/features/sessions/rail_entry.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/private_group_runtime.dart' show GroupSnapshot;

/// Who may rename a chat and which names a rename takes. The chat row's
/// menu, the group header and the rename dialog ask here.

/// A group's name is shared, so only its admin renames it, and only once
/// the group is ready.
bool groupOffersRename(GroupSnapshot group) =>
    group.isAdmin && group.state == 'ready';

/// Whether a chat row's menu offers Rename: a group asks
/// [groupOffersRename]; a private chat or a channel takes a personal name.
bool chatRowOffersRename(RailEntry entry) => switch (entry) {
      GroupRailEntry(:final group) => groupOffersRename(group),
      _ => true,
    };

/// Whether the rename dialog offers to drop a personal name. A group's name
/// is shared, so it has no personal name to drop.
bool offersNameReset(
  AnyConversationTarget target, {
  required bool hasPersonalName,
}) =>
    target.kind != ConversationKind.group && hasPersonalName;

/// Whether [name], already trimmed, may be saved: not empty, at most 64
/// code points, and free of control characters and line or paragraph
/// separators.
bool isValidChatName(String name) =>
    name.isNotEmpty &&
    name.runes.length <= 64 &&
    !name.runes.any(
      (r) =>
          r <= 0x1f || (r >= 0x7f && r <= 0x9f) || r == 0x2028 || r == 0x2029,
    );
