import 'package:flutter_test/flutter_test.dart';

import 'toast_host_cases.dart' as toast_host;
import 'toaster_cases.dart' as toaster;
import 'app_toasts_cases.dart' as app_toasts;

void main() {
  group('app_toasts', app_toasts.main);
  group('toast_host', toast_host.main);
  group('toaster', toaster.main);
}
