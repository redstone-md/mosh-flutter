// Notices and banners above a conversation share one test process;
// each case library keeps its own fixtures and setup.
import 'package:flutter_test/flutter_test.dart';

import 'conversation_banners_cases.dart' as conversation_banners;
import 'channel_screen_notice_cases.dart' as channel_screen_notice;
import 'group_screen_notice_cases.dart' as group_screen_notice;
import 'group_screen_rejoin_cases.dart' as group_screen_rejoin;
import 'dm_history_banner_cases.dart' as dm_history_banner;
import 'dm_revoked_screen_cases.dart' as dm_revoked_screen;
import 'conversation_notice_cases.dart' as conversation_notice;
import 'group_org_add_cases.dart' as group_org_add;

void main() {
  group('conversation_banners', conversation_banners.main);
  group('channel_screen_notice', channel_screen_notice.main);
  group('group_screen_notice', group_screen_notice.main);
  group('group_screen_rejoin', group_screen_rejoin.main);
  group('dm_history_banner', dm_history_banner.main);
  group('dm_revoked_screen', dm_revoked_screen.main);
  group('conversation_notice', conversation_notice.main);
  group('group_org_add', group_org_add.main);
}
