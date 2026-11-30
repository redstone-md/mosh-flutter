// The viewer's video on Android: the system's player shows the picture and
// the viewer's own controls drive it.
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:media_kit/media_kit.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/shared/media_viewer.dart';
import 'package:mosh/src/features/shared/system_player.dart';
import 'package:mosh/src/features/voice_call/call_screen_awake.dart';
import 'package:mosh/src/features/voice_call/call_video_textures.dart';
import 'package:mosh/src/rust/conversation/attachments.dart';
import 'package:video_player/video_player.dart';
import 'package:video_player_platform_interface/video_player_platform_interface.dart';

import '../../support/fake_video_platform.dart';
import '../../support/pump.dart';
import '../../support/screen_awake.dart';
import 'system_player_cases.dart' as system_player;
import 'screen_awake_cases.dart' as screen_awake;

void main() {
  group('system_player', system_player.main);
  group('screen_awake', screen_awake.main);
  late FakeVideoPlatform system;
  late FakeScreenAwake screen;

  setUp(() {
    system = FakeVideoPlatform()..size = const Size(640, 360);
    VideoPlayerPlatform.instance = system;
    screen = FakeScreenAwake.install();
  });

  /// Opens the viewer over [under], what else the app shows.
  Future<void> open(WidgetTester tester,
          {String mime = 'video/mp4', Widget under = const SizedBox()}) =>
      pumpScreen(
          tester,
          Stack(children: [
            under,
            MediaViewer(
                descriptor: AttachmentDescriptor(
                    attachmentId: 'clip',
                    contentHash: 'hash',
                    fileName: 'clip.mp4',
                    mime: mime,
                    totalSize: BigInt.from(1024)),
                src: 'http://127.0.0.1:4100/dm/peer/clip',
                onClose: () {},
                createPlayer: () => Player(platformPlayer: SystemPlayer())),
          ]));

  Future<void> close(WidgetTester tester, {Widget under = const SizedBox()}) =>
      pumpScreen(tester, under);

  testWidgets('a video plays in the system player until the viewer closes',
      (tester) async {
    await open(tester);

    expect(find.byType(VideoPlayer), findsOneWidget);
    expect(system.opened, ['http://127.0.0.1:4100/dm/peer/clip']);
    expect(system.calls, ['play']);
    expect(screen.awake, isTrue,
        reason: 'the display must not sleep mid-video');

    await close(tester);

    expect(system.calls, ['play', 'dispose 0']);
    expect(screen.awake, isFalse);
  });

  testWidgets('closing a video during a video call keeps the display awake',
      (tester) async {
    final video = ValueNotifier(
        const CallVideoPictures(remote: CallVideoPicture(8, 320, 180)));
    addTearDown(video.dispose);
    final call =
        CallScreenAwake(inCall: true, video: video, child: const SizedBox());

    await open(tester, under: call);
    await close(tester, under: call);

    expect(screen.awake, isTrue,
        reason: 'the call still shows video after the viewer closes');
  });

  testWidgets('the controls pause, resume and seek the video', (tester) async {
    await open(tester);

    await tester.tap(find.byIcon(MoshIcons.pause));
    await tester.pump();
    expect(find.byIcon(MoshIcons.play), findsOneWidget);
    await tester.tap(find.byIcon(MoshIcons.play));
    await tester.tapAt(tester.getCenter(find.byType(Slider)));
    await tester.pump();

    // The media is 4.2 seconds long; the slider's middle is 2.1 seconds in.
    expect(system.calls, ['play', 'pause', 'play', 'seek 2100']);
    await close(tester);
  });

  testWidgets('the video pauses in the background and stays paused',
      (tester) async {
    Future<void> pass(List<AppLifecycleState> states) async {
      states.forEach(tester.binding.handleAppLifecycleStateChanged);
      await tester.pump();
    }

    await open(tester);

    await pass(const [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
    ]);
    expect(system.calls, ['play', 'pause']);

    await pass(const [
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]);
    expect(system.calls, ['play', 'pause']);
    await close(tester);
  });

  testWidgets('a spinner shows while the video waits for its stream',
      (tester) async {
    await open(tester);
    expect(find.byType(CircularProgressIndicator), findsNothing);

    system.report(VideoEventType.bufferingStart);
    await tester.pump();
    await tester.pump();
    expect(find.byType(CircularProgressIndicator), findsOneWidget);

    system.report(VideoEventType.bufferingEnd);
    await tester.pumpAndSettle();
    expect(find.byType(CircularProgressIndicator), findsNothing);
    await close(tester);
  });

  testWidgets('a video whose stream died opens again from the controls',
      (tester) async {
    await open(tester);

    system.giveUp();
    await tester.pumpAndSettle();
    expect(find.byType(VideoPlayer), findsNothing);

    await tester.tap(find.byIcon(MoshIcons.play));
    await tester.pumpAndSettle();

    expect(system.opened, hasLength(2));
    expect(find.byType(VideoPlayer), findsOneWidget);
    await close(tester);
  });

  // Regression: a slider is as tall as it is allowed to be, and the card
  // of a sound once filled the viewer with it.
  testWidgets('the player of a sound is as tall as its controls',
      (tester) async {
    await open(tester, mime: 'audio/mp4');

    final play =
        tester.getRect(find.widgetWithIcon(IconButton, MoshIcons.pause));
    final card = tester.getRect(find
        .ancestor(of: find.byType(Slider), matching: find.byType(DecoratedBox))
        .first);
    expect(card.height, lessThan(play.height * 2));

    await close(tester);
  });

  testWidgets('a video the system cannot play says so', (tester) async {
    system.refuses = true;

    await open(tester);

    expect(find.text('This video cannot be played here'), findsOneWidget);
    expect(find.byType(VideoPlayer), findsNothing);
    expect(screen.awake, isFalse);
  });
}
