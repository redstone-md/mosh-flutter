import 'package:mosh/src/rust/org_runtime.dart' show OrgSnapshot, OrgMemberView;

/// The session [member] already has a DM with in [org], if any. A link
/// without a session id is an offer in flight, not a conversation to open.
String? linkedSessionId(OrgSnapshot org, OrgMemberView member) {
  for (final link in org.dmLinks) {
    final sessionId = link.sessionId;
    if (link.accountId == member.accountId &&
        sessionId != null &&
        sessionId.isNotEmpty) {
      return sessionId;
    }
  }
  return null;
}

/// Everyone a new org group is offered to: the roster minus us.
List<String> orgGroupInvitees(OrgSnapshot org) => org.members
    .where((m) => !m.isSelf)
    .map((m) => m.accountId)
    .toList(growable: false);

/// The label a new org group is created with: [label] trimmed, or none
/// when nothing is left.
String? orgGroupLabel(String label) =>
    label.trim().isEmpty ? null : label.trim();
