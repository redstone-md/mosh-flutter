// The DM screen and its drawer share one test process; each case
// library keeps its own fixtures and setup.
import 'package:flutter_test/flutter_test.dart';

import 'dm_anonymity_cases.dart' as dm_anonymity;
import 'dm_block_cases.dart' as dm_block;
import 'dm_screen_cases.dart' as dm_screen;
import 'dm_screen_voice_call_error_cases.dart' as dm_screen_voice_call_error;
import 'pending_dm_invitation_cases.dart' as pending_dm_invitation;
import 'conversation_peer_status_cases.dart' as conversation_peer_status;
import 'dm_state_cases.dart' as dm_state;
import 'dm_screen_mobile_breakpoint_cases.dart' as dm_screen_mobile_breakpoint;

void main() {
  group('dm_anonymity', dm_anonymity.main);
  group('dm_block', dm_block.main);
  group('dm_screen', dm_screen.main);
  group('dm_screen_voice_call_error', dm_screen_voice_call_error.main);
  group('pending_dm_invitation', pending_dm_invitation.main);
  group('conversation_peer_status', conversation_peer_status.main);
  group('dm_state', dm_state.main);
  group('dm_screen_mobile_breakpoint', dm_screen_mobile_breakpoint.main);
}
