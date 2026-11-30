// Related contract cases share one test process; fixtures stay library-private.
import 'package:flutter_test/flutter_test.dart';

import 'org_roster_cases.dart' as org_roster;
import 'rail_activity_cases.dart' as rail_activity;
import 'rail_entry_cases.dart' as rail_entry;
import 'rail_notice_cases.dart' as rail_notice;
import 'revoked_dm_badges_cases.dart' as revoked_dm_badges;

void main() {
  group('org_roster', org_roster.main);
  group('rail_activity', rail_activity.main);
  group('rail_entry', rail_entry.main);
  group('rail_notice', rail_notice.main);
  group('revoked_dm_badges', revoked_dm_badges.main);
}
