import 'package:flutter_test/flutter_test.dart';

import 'persistence_warning_banner_cases.dart' as persistence_warning_banner;
import 'persistence_warning_copy_cases.dart' as persistence_warning_copy;
import 'inline_error_cases.dart' as inline_error;
import 'mosh_notice_cases.dart' as mosh_notice;

void main() {
  group('inline_error', inline_error.main);
  group('mosh_notice', mosh_notice.main);
  group('persistence_warning_banner', persistence_warning_banner.main);
  group('persistence_warning_copy', persistence_warning_copy.main);
}
