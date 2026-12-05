import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/rust/private_group_runtime.dart' show GroupSnapshot;

/// The Top bar card's line for a group: the user's role, the membership,
/// the actual MLS state and the path the core's route policy gives it, then
/// what became of a rename that has not landed.
String groupHeaderLine(AppLocalizations l, GroupSnapshot group) => [
      if (group.isAdmin) l.groupAdminBadge,
      l.membersCount(group.memberCount.toInt()),
      l.groupMlsState(group.state),
      _exposure(l, group) ?? l.transportTor,
      if (_renameNote(l, group) case final note?) note,
    ].join(', ');

/// What must be read where [groupHeaderLine] does not fit, capitalised to
/// stand as the whole line: the rename note, else who sees the IP on a
/// group on Moss; null when neither applies.
String? groupHeaderUrgentLine(AppLocalizations l, GroupSnapshot group) =>
    switch (_renameNote(l, group) ?? _exposure(l, group)) {
      final note? => note[0].toUpperCase() + note.substring(1),
      null => null,
    };

/// The members see the IP of a group on Moss; null off it.
String? _exposure(AppLocalizations l, GroupSnapshot group) =>
    group.anonymous ? null : l.transportDirectExposedToMembers;

/// What became of a rename that has not landed; null once it has, or when
/// there was none.
String? _renameNote(AppLocalizations l, GroupSnapshot group) {
  if (group.nameStatus?.error != null) return l.chatNameRejectedLine;
  if (group.nameStatus?.pending == true) return l.chatNameWaiting;
  return null;
}
