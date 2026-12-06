import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/voice_call/call_button.dart';
import 'package:mosh/src/features/voice_call/call_media_view.dart';
import 'package:mosh/src/features/voice_call/call_view.dart';
import 'package:mosh/src/features/voice_call/call_view_state.dart';
import 'package:mosh/src/app/mosh_select.dart';
import 'package:mosh/src/features/voice_call/call_video_textures.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport/call_path.dart';
import '../../support/native_call_fixture.dart';
import '../../support/pump.dart';

void main() {
  testWidgets(
      'receive-only call exposes camera and microphone recovery at minimum width',
      (tester) async {
    tester.view.physicalSize = const Size(340, 360);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final actions = <CallViewAction>[];
    final call = _call();
    await pumpScreen(
        tester,
        Scaffold(
            body: CallView(
                call: call, onAction: actions.add, onDeviceSelected: (_) {})),
        settle: false);
    expect(find.text('Microphone unavailable. You can still listen.'),
        findsOneWidget);
    await tester.tap(find.byTooltip('Turn camera on'));
    await tester.tap(find.byTooltip('Mute'));
    await tester.tap(find.byTooltip('Hang up'));
    expect(actions,
        [CallViewAction.camera, CallViewAction.mute, CallViewAction.end]);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
      'device selection returns a call-bound command through shared selector',
      (tester) async {
    CallViewCommand? command;
    await pumpScreen(
        tester,
        Scaffold(
            body: CallView(
                call: _call(),
                onAction: (_) {},
                onDeviceSelected: (next) => command = next)),
        settle: false);
    await tester.tap(find.byTooltip('Call devices'));
    await tester.pumpAndSettle();
    expect(find.byType(MoshSelect<String?>), findsNWidgets(3));
    final input = tester
        .widget<MoshSelect<String?>>(find.byType(MoshSelect<String?>).first);
    input.onChanged!('mic');
    await tester.pumpAndSettle();
    expect(command!.sessionId, 'dm');
    expect(command!.callId, 'call');
    expect(command!.action, CallViewAction.selectInput);
    expect(command!.deviceId, 'mic');
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('native video and receive-only notice fit the minimum window',
      (tester) async {
    tester.view.physicalSize = const Size(340, 260);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final pictures = ValueNotifier(const CallVideoPictures(
        remote: CallVideoPicture(8, 1280, 720),
        local: CallVideoPicture(7, 320, 180)));
    addTearDown(pictures.dispose);
    for (final phase in [CallViewPhase.active, CallViewPhase.incoming]) {
      final call = CallViewState(
          sessionId: 'dm',
          callId: 'call',
          peer: 'Alice',
          phase: phase,
          media: CallMediaView.fromSnapshot(nativeCallSnapshot(camera: true)));
      await pumpScreen(
          tester,
          Scaffold(
              body: CallView(
                  call: call,
                  video: pictures,
                  onAction: (_) {},
                  onDeviceSelected: (_) {})),
          settle: false);
      await tester.pump(const Duration(milliseconds: 150));
      expect(tester.takeException(), isNull);
      for (final button in find.byType(CallButton).evaluate()) {
        expect(button.size, const Size.square(48));
      }
      expect(
          find.byTooltip(
              phase == CallViewPhase.active ? 'Hang up' : 'Decline call'),
          findsOneWidget);
    }
    await tester.pumpWidget(const SizedBox.shrink());
  });

  // Operator tags are self-declared: only Mosh's own is named, every other
  // relay is a network member, never a bare id or a name it chose.
  testWidgets('the header names the path that carried the last packet',
      (tester) async {
    const relays = [
      CallRelay(
          operatorName: 'mosh',
          operatorClass: RelayOperator.mosh,
          shortId: 'aaaa1111'),
      CallRelay(
          operatorName: '',
          operatorClass: RelayOperator.member,
          shortId: 'bbbb2222'),
      CallRelay(
          operatorName: 'op-c',
          operatorClass: RelayOperator.member,
          shortId: 'cccc3333'),
    ];
    for (final (route, path) in [
      (
        const CallRoute(
            kind: CallRouteKind.onion,
            relays: relays,
            askDirect: false,
            waits: false,
            fast: false),
        'through Moss relays: Mosh · network member · network member'
      ),
      (
        const CallRoute(
            kind: CallRouteKind.direct,
            relays: [],
            askDirect: false,
            waits: false,
            fast: false),
        'direct, they see your IP'
      ),
      (
        const CallRoute(
            kind: CallRouteKind.relayed,
            relays: [],
            askDirect: false,
            waits: false,
            fast: false),
        'through a Moss relay'
      ),
    ]) {
      await pumpScreen(tester,
          Scaffold(body: CallView(call: _call(route: route), onAction: (_) {})),
          settle: false);
      expect(find.text(path), findsOneWidget);
    }
    await pumpScreen(
        tester,
        Scaffold(
            body: CallView(
                call: _call(
                    route: const CallRoute(
                        kind: CallRouteKind.connecting,
                        relays: [],
                        askDirect: false,
                        waits: false,
                        fast: false)),
                onAction: (_) {})),
        settle: false);
    expect(find.textContaining('Moss'), findsNothing);
    expect(find.textContaining('IP'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}

CallViewState _call({CallRoute? route}) => CallViewState(
    sessionId: 'dm',
    callId: 'call',
    peer: 'Alice',
    phase: CallViewPhase.active,
    audioReady: true,
    media: CallMediaView.fromSnapshot(route == null
        ? nativeCallSnapshot()
        : nativeCallSnapshot(route: route)));
