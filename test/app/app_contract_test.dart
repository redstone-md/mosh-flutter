// Related contract cases share one test process; fixtures stay library-private.
import 'package:flutter_test/flutter_test.dart';

import 'mosh_controls_cases.dart' as mosh_controls;
import 'mosh_motion_theme_cases.dart' as mosh_motion_theme;
import 'mosh_segmented_cases.dart' as mosh_segmented;
import 'mosh_select_presentation_cases.dart' as mosh_select_presentation;
import 'mosh_theme_cases.dart' as mosh_theme;
import 'distribution_channel_cases.dart' as distribution_channel;

void main() {
  group('mosh_controls', mosh_controls.main);
  group('mosh_motion_theme', mosh_motion_theme.main);
  group('mosh_segmented', mosh_segmented.main);
  group('mosh_select_presentation', mosh_select_presentation.main);
  group('mosh_theme', mosh_theme.main);
  group('distribution_channel', distribution_channel.main);
}
