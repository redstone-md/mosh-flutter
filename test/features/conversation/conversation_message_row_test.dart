// One message row, its bubble, its ticks and its grouping share one
// test process; each case library keeps its own fixtures and setup.
import 'package:flutter_test/flutter_test.dart';

import 'conversation_message_row_cases.dart' as conversation_message_row;
import 'dm_message_row_call_event_cases.dart' as dm_message_row_call_event;
import 'dm_helpers_cases.dart' as dm_helpers;
import 'conversation_bubble_layout_cases.dart' as conversation_bubble_layout;
import 'conversation_grouping_cases.dart' as conversation_grouping;

void main() {
  group('conversation_message_row', conversation_message_row.main);
  group('dm_message_row_call_event', dm_message_row_call_event.main);
  group('dm_helpers', dm_helpers.main);
  group('conversation_bubble_layout', conversation_bubble_layout.main);
  group('conversation_grouping', conversation_grouping.main);
}
