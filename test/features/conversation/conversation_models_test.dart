// Related contract cases share one test process; fixtures stay library-private.
import 'package:flutter_test/flutter_test.dart';

import 'peer_label_cases.dart' as peer_label;
import 'message_selection_model_cases.dart' as message_selection_model;
import 'conversation_snapshot_cases.dart' as conversation_snapshot;
import 'conversation_dm_offer_cases.dart' as conversation_dm_offer;
import 'group_header_line_cases.dart' as group_header_line;
import 'conversation_leave_prompt_cases.dart' as conversation_leave_prompt;
import 'chat_rename_rules_cases.dart' as chat_rename_rules;
import 'conversation_screen_rules_cases.dart' as conversation_screen_rules;
import 'call_log_summary_cases.dart' as call_log_summary;
import 'history_notice_cases.dart' as history_notice;

void main() {
  group('peer_label', peer_label.main);
  group('message_selection_model', message_selection_model.main);
  group('conversation_snapshot', conversation_snapshot.main);
  group('conversation_dm_offer', conversation_dm_offer.main);
  group('group_header_line', group_header_line.main);
  group('conversation_leave_prompt', conversation_leave_prompt.main);
  group('chat_rename_rules', chat_rename_rules.main);
  group('conversation_screen_rules', conversation_screen_rules.main);
  group('call_log_summary', call_log_summary.main);
  group('history_notice', history_notice.main);
}
