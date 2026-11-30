// Everything that keeps the display awake shares one platform switch.
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/shared/screen_awake.dart';

import '../../support/screen_awake.dart';

void main() {
  late FakeScreenAwake screen;

  setUp(() => screen = FakeScreenAwake.install());

  test('the display sleeps only once every hold is back', () {
    ScreenAwake.hold();
    ScreenAwake.hold();
    ScreenAwake.release();
    expect(screen.awake, isTrue);

    ScreenAwake.release();
    expect(screen.toggles, [true, false]);
  });

  test('a platform that cannot keep the display awake is not an error',
      () async {
    screen.refusal = StateError('no screen saver service');

    ScreenAwake.hold();
    ScreenAwake.release();
    await pumpEventQueue();

    expect(screen.toggles, [true, false]);
  });
}
