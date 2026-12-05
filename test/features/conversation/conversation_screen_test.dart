// The conversation screen every kind shares: one test process, and
// each case library keeps its own fixtures and setup.
import 'package:flutter_test/flutter_test.dart';

import 'conversation_close_flow_cases.dart' as conversation_close_flow;
import 'conversation_mark_viewed_cases.dart' as conversation_mark_viewed;
import 'conversation_message_retry_cases.dart' as conversation_message_retry;
import 'conversation_unread_divider_cases.dart' as conversation_unread_divider;
import 'conversation_header_layout_cases.dart' as conversation_header_layout;
import 'group_screen_header_cases.dart' as group_screen_header;
import 'channel_path_cases.dart' as channel_path;
import 'conversation_filter_cases.dart' as conversation_filter;

void main() {
  group('conversation_close_flow', conversation_close_flow.main);
  group('conversation_mark_viewed', conversation_mark_viewed.main);
  group('conversation_message_retry', conversation_message_retry.main);
  group('conversation_unread_divider', conversation_unread_divider.main);
  group('conversation_header_layout', conversation_header_layout.main);
  group('group_screen_header', group_screen_header.main);
  group('channel_path', channel_path.main);
  group('conversation_filter', conversation_filter.main);
}
