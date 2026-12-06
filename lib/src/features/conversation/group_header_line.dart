import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/shared/tor_route.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport/tor/status.dart';
import 'package:mosh/src/rust/private_group_runtime.dart' show GroupSnapshot;

/// The Top bar card's line for a group: the user's role, the membership,
/// the actual MLS state and the path the core's route policy gives it, as
/// [tor] really runs for a group off Moss, then what became of a rename
/// that has not landed.
String groupHeaderLine(AppLocalizations l, GroupSnapshot group,
        {TorStatus? tor}) =>
    [
      if (group.isAdmin) l.groupAdminBadge,
      l.membersCount(group.memberCount.toInt()),
      l.groupMlsState(group.state),
      _routeWarning(l, group, tor) ?? l.transportTor,
      if (_renameNote(l, group) case final note?) note,
    ].join(', ');

/// What must be read where [groupHeaderLine] does not fit, capitalised to
/// stand as the whole line: the rename note, else who sees the IP on a
/// group on Moss or why a group off it waits for Tor; null when none
/// applies.
String? groupHeaderUrgentLine(AppLocalizations l, GroupSnapshot group,
        {TorStatus? tor}) =>
    switch (_renameNote(l, group) ?? _routeWarning(l, group, tor)) {
      final note? => note[0].toUpperCase() + note.substring(1),
      null => null,
    };

/// The members see the IP of a group on Moss; a group off it may wait for
/// Tor. Null for a group on a running Tor.
String? _routeWarning(
        AppLocalizations l, GroupSnapshot group, TorStatus? tor) =>
    group.anonymous ? torTrouble(l, tor) : l.transportDirectExposedToMembers;

/// What became of a rename that has not landed; null once it has, or when
/// there was none.
String? _renameNote(AppLocalizations l, GroupSnapshot group) {
  if (group.nameStatus?.error != null) return l.chatNameRejectedLine;
  if (group.nameStatus?.pending == true) return l.chatNameWaiting;
  return null;
}
