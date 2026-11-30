// While a call's video is on screen the display does not sleep; once the
// video goes, the system's own auto-lock returns.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/voice_call/call_screen_awake.dart';
import 'package:mosh/src/features/voice_call/call_video_textures.dart';

import '../../support/screen_awake.dart';

const _picture = CallVideoPicture(8, 320, 180);

void main() {
  late FakeScreenAwake screen;
  late ValueNotifier<CallVideoPictures> video;

  setUp(() {
    screen = FakeScreenAwake.install();
    video = ValueNotifier(const CallVideoPictures());
  });
  tearDown(() => video.dispose());

  Future<void> call(WidgetTester tester, {bool inCall = true}) =>
      tester.pumpWidget(CallScreenAwake(
          inCall: inCall, video: video, child: const SizedBox()));

  testWidgets('the display stays awake while the peer\'s video shows',
      (tester) async {
    await call(tester);
    video.value = const CallVideoPictures(remote: _picture);

    expect(screen.awake, isTrue);
  });

  testWidgets('your own camera alone keeps it awake until both are off',
      (tester) async {
    await call(tester);
    video.value = const CallVideoPictures(local: _picture);
    expect(screen.awake, isTrue);

    video.value = const CallVideoPictures();
    expect(screen.toggles, [true, false]);
  });

  testWidgets('the end of the call lets the display sleep', (tester) async {
    video.value = const CallVideoPictures(local: _picture, remote: _picture);
    await call(tester);
    expect(screen.awake, isTrue);

    await call(tester, inCall: false);
    expect(screen.toggles, [true, false]);

    await tester.pumpWidget(const SizedBox());
    expect(screen.toggles, [true, false]);
  });

  testWidgets('a call without video never touches the display', (tester) async {
    await call(tester);
    await tester.pumpWidget(const SizedBox());

    expect(screen.toggles, isEmpty);
  });

  testWidgets('the app off screen lets the display sleep until it returns',
      (tester) async {
    addTearDown(() => tester.binding
        .handleAppLifecycleStateChanged(AppLifecycleState.resumed));
    Future<void> pass(List<AppLifecycleState> states) async {
      states.forEach(tester.binding.handleAppLifecycleStateChanged);
      await tester.pump();
    }

    video.value = const CallVideoPictures(remote: _picture);
    await call(tester);

    await pass(const [AppLifecycleState.inactive]);
    expect(screen.awake, isTrue,
        reason: 'picture-in-picture and an unfocused window still show it');

    await pass(const [AppLifecycleState.hidden, AppLifecycleState.paused]);
    expect(screen.awake, isFalse);

    await pass(const [
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]);
    expect(screen.toggles, [true, false, true]);
  });

  testWidgets(
      'a platform that cannot keep the display awake leaves the call be',
      (tester) async {
    screen.refusal = StateError('no screen saver service');
    video.value = const CallVideoPictures(remote: _picture);
    await call(tester);
    await tester.pump();

    expect(screen.toggles, [true]);
    expect(tester.takeException(), isNull);
  });
}
