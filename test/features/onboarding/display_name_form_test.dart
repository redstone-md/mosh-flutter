// Related onboarding contracts share a process; fixtures stay library-private.
import 'package:flutter_test/flutter_test.dart';

import 'display_name_form_cases.dart' as display_name_form;
import 'display_name_limit_cases.dart' as display_name_limit;

void main() {
  group('display_name_form', display_name_form.main);
  group('DisplayNameLimit', display_name_limit.main);
}
