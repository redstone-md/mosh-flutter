import 'dart:ui' show PointerDeviceKind;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/voice_call/call_media_view.dart';
import 'package:mosh/src/features/voice_call/call_video_stage.dart';
import 'package:mosh/src/features/voice_call/call_video_surfaces.dart';
import 'package:mosh/src/features/voice_call/call_video_textures.dart';
import 'package:mosh/src/features/voice_call/call_view.dart';
import 'package:mosh/src/features/voice_call/call_view_state.dart';
import 'package:mosh/src/features/voice_call/call_window_parts.dart';
import 'package:mosh/src/state/call_preview_layout_provider.dart';

import '../../support/native_call_fixture.dart';
import '../../support/pump.dart';

const _wide = CallVideoPicture(8, 1280, 720);
const _upright = CallVideoPicture(8, 720, 1280);
const _webcam = CallVideoPicture(7, 320, 180);
const _phoneCamera = CallVideoPicture(7, 180, 320);

final _preview = find.bySemanticsLabel('Your camera preview');

/// The layout kept in memory instead of the app data directory.
class _Store extends CallPreviewLayoutStore {
  _Store([this.saved]) : super(null);
  CallPreviewLayout? saved;

  @override
  CallPreviewLayout read() => saved ?? const CallPreviewLayout();

  @override
  Future<void> write(CallPreviewLayout layout) async => saved = layout;
}

/// The open call in a window of [size] over [remote] and your [local]
/// camera, shown; reads the local surface it last reported.
Future<List<int> Function()> _open(WidgetTester tester, _Store store,
    {Size size = const Size(1280, 720),
    CallVideoPicture remote = _wide,
    CallVideoPicture local = _webcam,
    bool cameraFailed = false}) async {
  CallVideoSurfaces? reported;
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final video = ValueNotifier(CallVideoPictures(remote: remote, local: local));
  addTearDown(video.dispose);
  await pumpScreen(
      tester,
      Scaffold(
          body: CallVideoSurfaceScope(
              onSurfaces: (value) => reported = value,
              child: CallView(
                  call: CallViewState(
                      sessionId: 'dm',
                      callId: 'call',
                      peer: 'Alice',
                      phase: CallViewPhase.active,
                      audioReady: true,
                      media: CallMediaView.fromSnapshot(nativeCallSnapshot(
                          microphone: true,
                          camera: !cameraFailed,
                          cameraFailed: cameraFailed,
                          remoteCamera: true))),
                  video: video,
                  onAction: (_) {}))),
      overrides: [callPreviewLayoutStoreProvider.overrideWithValue(store)],
      settle: false);
  await tester.pump(const Duration(milliseconds: 150));
  addTearDown(() => tester.pumpWidget(const SizedBox.shrink()));
  return () => [reported!.local.width, reported!.local.height];
}

/// The room your own camera has: between the top row and the dock, 12 px
/// in from them and from the window's sides.
Rect _room(WidgetTester tester) => Rect.fromLTRB(
        0,
        tester.getRect(find.byType(CallTopRow)).bottom,
        tester.view.physicalSize.width,
        tester.getRect(find.byType(CallFoot)).top)
    .deflate(12);

double _longer(WidgetTester tester) => tester.getSize(_preview).longestSide;

void main() {
  testWidgets(
      'your own camera takes the free field beside an upright picture, '
      'clear of the top row and the dock', (tester) async {
    await _open(tester, _Store(), remote: _upright);
    final preview = tester.getRect(_preview);
    expect(
        preview.overlaps(tester.getRect(find.byType(CallVideoStage))), isFalse);
    final room = _room(tester);
    expect(preview.bottomRight, room.bottomRight);
  });

  testWidgets(
      'on a phone held upright it takes the free field under a wide picture',
      (tester) async {
    await _open(tester, _Store(),
        size: const Size(390, 844), local: _phoneCamera);
    final preview = tester.getRect(_preview);
    expect(
        preview.overlaps(tester.getRect(find.byType(CallVideoStage))), isFalse);
    expect(preview.bottomRight, _room(tester).bottomRight);
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));

  testWidgets('a notice over the dock keeps your own camera above it',
      (tester) async {
    await _open(tester, _Store(),
        size: const Size(390, 844), local: _phoneCamera, cameraFailed: true);
    final notice = find.textContaining('Camera unavailable');
    expect(notice, findsOneWidget);
    expect(tester.getRect(_preview).bottom,
        lessThanOrEqualTo(tester.getRect(notice).top));
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));

  testWidgets(
      'a dragged preview settles in the nearest corner, where the next call '
      'opens it', (tester) async {
    final store = _Store();
    await _open(tester, store);
    final finger = await tester.startGesture(tester.getCenter(_preview));
    for (var step = 0; step < 10; step++) {
      await finger.moveBy(const Offset(-90, -30));
      await tester.pump();
    }
    await finger.up();
    await tester.pumpAndSettle();
    expect(tester.getRect(_preview).topLeft, _room(tester).topLeft);
    expect(store.saved?.corner, CallPreviewCorner.topLeft);

    await tester.pumpWidget(const SizedBox.shrink());
    await _open(tester, store);
    expect(tester.getRect(_preview).topLeft, _room(tester).topLeft);
  });

  testWidgets(
      'its inner edge resizes it between its bounds in place, and the core '
      'hears of each size', (tester) async {
    final store = _Store();
    final surfaces = await _open(tester, store);
    final room = _room(tester);
    // The room is lower than it is wide: sizes are shares of its height.
    final most = room.height * 0.6;
    final edge = tester.getRect(_preview).centerLeft + const Offset(2, 0);
    final mouse =
        await tester.startGesture(edge, kind: PointerDeviceKind.mouse);
    await mouse.moveBy(const Offset(-2000, 0));
    await tester.pump();
    expect(_longer(tester), closeTo(most, 0.01));
    expect(tester.getRect(_preview).bottomRight, room.bottomRight,
        reason: 'an edge resizes; it does not move');
    await tester.pump();
    expect(surfaces(), [most.ceil(), most.ceil()]);
    // Past the bound the pointer has gone nowhere: the way back resizes at
    // once.
    await mouse.moveBy(const Offset(20, 0));
    await tester.pump();
    expect(_longer(tester), lessThan(most));

    await mouse.moveBy(const Offset(3000, 0));
    await mouse.up();
    await tester.pumpAndSettle();
    expect(_longer(tester), 96);
    expect(surfaces(), [96, 96]);
    expect(store.saved?.share, closeTo(96 / room.height, 0.0001));
  });

  testWidgets('a trackpad pinch resizes it and its scroll leaves it in place',
      (tester) async {
    final store = _Store();
    await _open(tester, store);
    final before = tester.getRect(_preview);
    final pad = await tester.createGesture(kind: PointerDeviceKind.trackpad);
    await pad.panZoomStart(before.center);
    for (var step = 1; step <= 4; step++) {
      await pad.panZoomUpdate(before.center,
          pan: Offset(-100.0 * step, -60.0 * step), scale: 1 + step / 4);
      await tester.pump();
    }
    await pad.panZoomEnd();
    await tester.pumpAndSettle();
    final after = tester.getRect(_preview);
    expect(after.bottomRight, before.bottomRight);
    expect(after.longestSide, greaterThan(before.longestSide));
    expect(store.saved?.corner, CallPreviewCorner.bottomRight);
  });

  testWidgets('a pinch resizes it between its bounds', (tester) async {
    await _open(tester, _Store());
    final most = _room(tester).height * 0.6;

    /// Two fingers [from] px apart on the preview end [to] px apart.
    Future<void> pinch(double from, double to) async {
      final middle = tester.getCenter(_preview);
      final a = await tester.startGesture(middle - Offset(from / 2, 0));
      final b =
          await tester.startGesture(middle + Offset(from / 2, 0), pointer: 2);
      await tester.pump();
      final step = Offset((to - from) / 8, 0);
      for (var i = 0; i < 4; i++) {
        await a.moveBy(-step);
        await b.moveBy(step);
        await tester.pump();
      }
      await a.up();
      await b.up();
      await tester.pumpAndSettle();
    }

    await pinch(40, 440);
    expect(_longer(tester), closeTo(most, 0.01));
    await pinch(160, 16);
    expect(_longer(tester), 96);
  });

  testWidgets(
      'the keyboard moves it to another corner at once under reduced motion '
      'and resizes it', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final store = _Store();
    await _open(tester, store);
    Focus.of(tester.element(find.descendant(
            of: _preview, matching: find.byType(GestureDetector))))
        .requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.pump();
    expect(tester.getRect(_preview).topRight, _room(tester).topRight);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await tester.pump();
    expect(tester.getRect(_preview).topLeft, _room(tester).topLeft);
    expect(store.saved?.corner, CallPreviewCorner.topLeft);

    final before = _longer(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.equal);
    await tester.pump();
    expect(
        _longer(tester), closeTo(before + _room(tester).height * 0.05, 0.01));
  });
}
