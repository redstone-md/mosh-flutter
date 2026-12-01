// Related onboarding contracts share a process; fixtures stay library-private.
import 'package:flutter_test/flutter_test.dart';

import 'first_run_profile_cases.dart' as first_run_profile;
import 'first_run_store_cases.dart' as first_run_store;

void main() {
  group('first_run_store', first_run_store.main);
  group('FirstRunProfile', first_run_profile.main);
}
