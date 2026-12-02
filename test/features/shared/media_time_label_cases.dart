// The position/duration label of the viewer's playback controls.
//
// Audit (2026-09-21) MEDIUM: the live "m:ss / m:ss" label rendered with
// proportional digits inside its fixed 80px box, so the text reflowed on
// every position tick. This pins the label's text and its tabular figures.

import 'package:mosh/src/app/mosh_theme.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/features/shared/media_viewer.dart';

void main() {
  Future<void> pumpLabel(WidgetTester tester, Duration position) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: moshThemeData,
        home: Scaffold(
          body: Center(
            child: MediaTimeLabel(
              position: position,
              duration: const Duration(minutes: 1, seconds: 5),
            ),
          ),
        ),
      ),
    );
  }

  testWidgets('renders m:ss / m:ss with tabular figures', (tester) async {
    await pumpLabel(tester, const Duration(seconds: 42));

    final text = tester.widget<Text>(find.text('0:42 / 1:05'));
    expect(text.style!.fontFeatures, contains(FontFeature.tabularFigures()));
  });

  testWidgets('a position before the start reads as zero', (tester) async {
    await pumpLabel(tester, const Duration(seconds: -5));

    expect(find.text('0:00 / 1:05'), findsOneWidget);
  });

  testWidgets('long durations stay on one line inside the 80px slot',
      (tester) async {
    // 2h13 / 2h15: "133:00 / 135:00" is wider than the fixed 80px slot; the
    // label must scale down instead of wrapping and changing the controls
    // row height (CodeAnt #12 comment on media_viewer.dart).
    await tester.pumpWidget(
      MaterialApp(
        theme: moshThemeData,
        home: Scaffold(
          body: Center(
            child: SizedBox(
              width: 80,
              child: MediaTimeLabel(
                position: const Duration(hours: 2, minutes: 13),
                duration: const Duration(hours: 2, minutes: 15),
              ),
            ),
          ),
        ),
      ),
    );

    expect(find.text('133:00 / 135:00'), findsOneWidget);
    final rect = tester.getRect(find.text('133:00 / 135:00'));
    expect(rect.height, lessThan(24));
  });
}
