import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/rust/private_group_runtime.dart' show GroupSnapshot;

/// The Top bar card's line for a group: the user's role, the membership and
/// the actual MLS state, then what became of a rename that has not landed.
String groupHeaderLine(AppLocalizations l, GroupSnapshot group) => [
      if (group.isAdmin) l.groupAdminBadge,
      l.membersCount(group.memberCount.toInt()),
      l.groupMlsState(group.state),
      if (groupRenameNote(l, group) case final note?) note,
    ].join(', ');

/// The rename note alone, capitalised to stand as the whole line where
/// [groupHeaderLine] does not fit; null when there is no note.
String? groupHeaderUrgentLine(AppLocalizations l, GroupSnapshot group) =>
    switch (groupRenameNote(l, group)) {
      final note? => note[0].toUpperCase() + note.substring(1),
      null => null,
    };

/// What became of a rename that has not landed; null once it has, or when
/// there was none.
String? groupRenameNote(AppLocalizations l, GroupSnapshot group) {
  if (group.nameStatus?.error != null) return l.chatNameRejectedLine;
  if (group.nameStatus?.pending == true) return l.chatNameWaiting;
  return null;
}
