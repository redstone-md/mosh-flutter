// Related onboarding contracts share a process; fixtures stay library-private.
import 'package:flutter_test/flutter_test.dart';

import 'first_run_provider_cases.dart' as first_run_provider;
import 'identity_history_cases.dart' as identity_history;
import 'setup_device_controls_cases.dart' as setup_device_controls;

void main() {
  group('first_run_provider', first_run_provider.main);
  group('hasIdentityHistory', identity_history.main);
  group('setupDeviceControls', setup_device_controls.main);
}
