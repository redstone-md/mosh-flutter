// Everything that keeps the display awake shares one platform switch, which
// is on while a hold is taken and the app is on screen.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/shared/screen_awake.dart';

import '../../support/screen_awake.dart';

void main() {
  late FakeScreenAwake screen;

  setUp(() => screen = FakeScreenAwake.install());

  testWidgets('the display sleeps only once every hold is back', (_) async {
    ScreenAwake.hold();
    ScreenAwake.hold();
    ScreenAwake.release();
    expect(screen.awake, isTrue);

    ScreenAwake.release();
    expect(screen.toggles, [true, false]);
  });

  testWidgets('a platform that cannot keep the display awake is not an error',
      (tester) async {
    screen.refusal = StateError('no screen saver service');

    ScreenAwake.hold();
    ScreenAwake.release();
    await tester.pump();

    expect(screen.toggles, [true, false]);
    expect(screen.awake, isFalse);
  });

  testWidgets('the app off screen lets the display sleep until it returns',
      (tester) async {
    addTearDown(() {
      ScreenAwake.release();
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    });
    void pass(List<AppLifecycleState> states) =>
        states.forEach(tester.binding.handleAppLifecycleStateChanged);

    ScreenAwake.hold();

    pass(const [AppLifecycleState.inactive]);
    expect(screen.awake, isTrue,
        reason: 'picture-in-picture and an unfocused window still show it');

    pass(const [AppLifecycleState.hidden, AppLifecycleState.paused]);
    expect(screen.awake, isFalse);

    pass(const [
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]);
    expect(screen.toggles, [true, false, true]);
  });
}
