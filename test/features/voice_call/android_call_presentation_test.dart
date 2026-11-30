import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'dart:async';
import 'package:flutter/services.dart';
import 'package:mosh/src/features/voice_call/android_call_presentation.dart';
import 'package:mosh/src/features/voice_call/android_pip_overlay.dart';
import 'package:mosh/src/features/voice_call/floating_call_view.dart';
import 'package:mosh/src/app/mosh_select.dart';
import 'package:mosh/src/app/mosh_theme.dart';
import 'package:mosh/src/features/voice_call/call_view.dart';
import 'package:mosh/src/features/voice_call/call_view_state.dart';
import 'package:mosh/src/features/voice_call/call_video_stage.dart';
import 'package:mosh/src/features/voice_call/voice_call_host.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/rust/native_call/types.dart' as native;
import 'package:mosh/src/state/gateway_provider.dart';
import 'package:mosh/src/state/native_call_owner_provider.dart';
import '../../support/message_builders.dart';
import '../../support/native_call_fixture.dart';
import '../../support/pump_route.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';
import '../../support/settings.dart';
import '../../support/voice_recorder.dart';

void main() {
  for (final video in [false, true]) {
    testWidgets(
        'Android voice/video=$video: minimize and routes preserve the call',
        (tester) async {
      VoiceRecorderProbe(tester);
      tester.view.physicalSize = const Size(400, 800);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final gateway = ScriptableGateway()
        ..seedSessions([
          TestSnapshots.dm(
              sessionId: 'dm', activeCall: TestCalls.active(callId: 'call')),
        ]);
      final bridge = ScriptableBridge(conversations: gateway.conversations);
      mockCallVideoPlugin(tester);
      for (var i = 0; i < 20; i++) {
        bridge.respondNext(
            BridgeMethod.nativeCallSnapshot,
            Future.value(nativeCallSnapshot(
                remoteCamera: video,
                remoteVideo: video
                    ? const native.Surface(width: 320, height: 180)
                    : const native.Surface(width: 0, height: 0))));
      }
      final owner = NativeCallOwner(bridge, () async => true);
      final messenger = tester.binding.defaultBinaryMessenger;
      final configurations = <MethodCall>[];
      messenger.setMockMethodCallHandler(AndroidCallPresentation.channel,
          (call) async {
        configurations.add(call);
        return null;
      });
      final presentation = AndroidCallPresentation();
      addTearDown(() {
        presentation.dispose();
        messenger.setMockMethodCallHandler(
            AndroidCallPresentation.channel, null);
      });
      final container = ProviderContainer(overrides: [
        ...settingsAudioOverrides(),
        gatewayProvider.overrideWithValue(gateway),
        bridgeFacadeProvider.overrideWithValue(bridge),
        nativeCallOwnerProvider.overrideWithValue(owner),
        androidCallPresentationProvider.overrideWithValue(presentation),
      ]);
      addTearDown(container.dispose);
      final router = await pumpRoute(tester, AppRoutes.dmFor('dm'),
          container: container,
          settle: false,
          builder: (context, child) => Theme(
              data: moshThemeData, child: AndroidPipOverlay(child: child!)));
      for (var i = 0; i < 4; i++) {
        await tester.pump(const Duration(milliseconds: 25));
      }
      await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump();
      expect(find.byType(VoiceCallHost), findsOneWidget);
      expect(
          tester.widget<CallView>(find.byType(CallView)).form, CallForm.open);
      expect(find.byType(Texture), video ? findsWidgets : findsNothing);
      expect(bridge.lastCall(BridgeMethod.nativeCallShowVideoAt)?.args,
          video ? _full : isNull,
          reason: 'the full call view reports its stage to Rust');
      expect(find.byTooltip('Turn camera on'), findsOneWidget);
      expect(bridge.countOf(BridgeMethod.nativeCallPrepare), 1);

      await tester.tap(find.byTooltip('Call devices'));
      await tester.pumpAndSettle();
      expect(find.byType(MoshSelect<String?>), findsNWidgets(3));
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.byType(MoshSelect<String?>), findsNothing);
      expect(
          tester.widget<CallView>(find.byType(CallView)).form, CallForm.open);

      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(tester.widget<CallView>(find.byType(CallView)).form,
          video ? CallForm.tile : CallForm.strip);
      expect(
          find.byType(FloatingCallView), video ? findsOneWidget : findsNothing);
      if (video) {
        expect(bridge.lastCall(BridgeMethod.nativeCallShowVideoAt)?.args,
            _minimized,
            reason: 'the minimized view reports its smaller stage');
        final before = tester.getTopLeft(find.byType(FloatingCallView));
        await tester.drag(
            find.byType(FloatingCallView), const Offset(-80, 180));
        await tester.pumpAndSettle();
        expect(tester.getTopLeft(find.byType(FloatingCallView)).dy,
            greaterThan(before.dy));
      }
      router.go(AppRoutes.settings);
      await tester.pumpAndSettle();
      expect(
          find.byType(FloatingCallView), video ? findsOneWidget : findsNothing);
      await tester.tap(
          video ? find.byType(CallVideoStage) : find.byTooltip('Expand call'));
      await tester.pumpAndSettle();
      expect(
          tester.widget<CallView>(find.byType(CallView)).form, CallForm.open);
      await tester.tap(find.byTooltip('Minimize call'));
      await tester.pumpAndSettle();
      expect(
          find.byType(FloatingCallView), video ? findsOneWidget : findsNothing);

      expect(
          configurations.last.arguments, {'call': 'dm/call', 'video': video});
      if (video) {
        await tester.tap(find.byType(CallVideoStage));
        await tester.pumpAndSettle();
        await tester.tap(find.byTooltip('Call devices'));
        await tester.pumpAndSettle();
        expect(find.byType(MoshSelect<String?>), findsNWidgets(3));
        await _nativeEvent(tester, 'mode', {'call': 'dm/call', 'pip': true});
        tester.view.physicalSize = const Size(256, 144);
        await tester.pumpAndSettle();
        expect(find.byType(CallView), findsNothing,
            reason: 'PiP contains video, not controls or chats');
        expect(find.byType(Texture), findsOneWidget,
            reason: 'PiP shows the remote video');
        expect(find.text('Settings'), findsNothing);
        expect(find.byType(MoshSelect<String?>), findsNothing,
            reason: 'root Navigator dialogs must also be hidden in system PiP');
        expect(tester.takeException(), isNull,
            reason: 'hidden routes must not relayout into PiP dimensions');
        expect(bridge.lastCall(BridgeMethod.nativeCallShowVideoAt)?.args, _full,
            reason: 'the offstage call view still needs its full stage');
        tester.view.physicalSize = const Size(400, 800);
        await _nativeEvent(tester, 'mode', {'call': 'dm/call', 'pip': false});
        await tester.pumpAndSettle();
        expect(find.byType(MoshSelect<String?>), findsNWidgets(3));
        await tester.binding.handlePopRoute();
        await tester.pumpAndSettle();
        await tester.tap(find.byTooltip('Minimize call'));
        await tester.pumpAndSettle();
        expect(find.byType(FloatingCallView),
            video ? findsOneWidget : findsNothing);
      }
      expect(bridge.countOf(BridgeMethod.callEnd), 0);
      expect(bridge.countOf(BridgeMethod.nativeCallPrepare), 1);
      await _nativeEvent(tester, 'closed', {'call': 'dm/old-call'});
      expect(bridge.countOf(BridgeMethod.callEnd), 0,
          reason: 'stale PiP close is fenced');
      await _nativeEvent(tester, 'closed', {'call': 'dm/call'});
      await tester.pumpAndSettle();
      expect(bridge.countOf(BridgeMethod.callEnd), 1);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
      owner.dispose();
    }, variant: TargetPlatformVariant.only(TargetPlatform.android));
  }
}

Future<void> _nativeEvent(
    WidgetTester tester, String method, Map<String, Object> args) async {
  final reply = Completer<ByteData?>();
  tester.binding.defaultBinaryMessenger.handlePlatformMessage(
      AndroidCallPresentation.channel.name,
      const StandardMethodCodec()
          .encodeMethodCall(MethodCall(method, {'generation': 1, ...args})),
      reply.complete);
  await reply.future;
}

/// At a device pixel ratio of one: the open call's 400x225 stage, as wide
/// as the phone's screen, with your own camera's square of 151 px, two
/// fifths of the 376 px its room is wide; and the floating view's 196x111
/// stage with a quarter-width preview a sixtieth of its width from its edges.
const _full = {
  'local': [151, 151],
  'remote': [400, 225],
};
const _minimized = {
  'local': [49, 104],
  'remote': [196, 111],
};
