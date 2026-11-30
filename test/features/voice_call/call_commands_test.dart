// Related contract cases share one test process; fixtures stay library-private.
import 'package:flutter_test/flutter_test.dart';

import 'call_control_gate_cases.dart' as call_control_gate;
import 'call_controls_cases.dart' as call_controls;
import 'call_dialog_cases.dart' as call_dialog;
import 'call_ringing_cases.dart' as call_ringing;
import 'call_status_cases.dart' as call_status;
import 'call_view_state_cases.dart' as call_view_state;

void main() {
  group('call_control_gate', call_control_gate.main);
  group('call_controls', call_controls.main);
  group('call_dialog', call_dialog.main);
  group('call_ringing', call_ringing.main);
  group('call_status', call_status.main);
  group('call_view_state', call_view_state.main);
}
