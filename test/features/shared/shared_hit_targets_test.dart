import 'package:flutter_test/flutter_test.dart';

import 'hit_area_cases.dart' as hit_area;
import 'media_time_label_cases.dart' as media_time_label;
import 'press_scale_cases.dart' as press_scale;
import 'page_header_cases.dart' as page_header;
import 'search_field_cases.dart' as search_field;
import 'read_receipts_toggle_cases.dart' as read_receipts_toggle;

void main() {
  group('page_header', page_header.main);
  group('search_field', search_field.main);
  group('read_receipts_toggle', read_receipts_toggle.main);
  group('hit_area', hit_area.main);
  group('media_time_label', media_time_label.main);
  group('press_scale', press_scale.main);
}
