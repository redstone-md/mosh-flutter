import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/app/mosh_motion_theme.dart';
import 'package:mosh/src/app/mosh_theme.dart';

void main() {
  group('moshMotionTheme', () {
    test('reduce motion on', () {
      final theme = buildMoshTheme();
      expect(moshMotionTheme(theme, reduceMotion: true),
          theme.copyWith(splashFactory: NoSplash.splashFactory));
    });

    test('reduce motion off', () {
      final theme = buildMoshTheme();
      expect(moshMotionTheme(theme, reduceMotion: false), same(theme));
    });
  });
}
