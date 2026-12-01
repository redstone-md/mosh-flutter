import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/voice_call/call_view.dart';
import 'package:mosh/src/features/voice_call/call_view_state.dart';
import 'package:mosh/src/features/voice_call/voice_call_layer.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';
import 'package:mosh/src/state/conversation_providers.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import 'package:mosh/src/state/native_call_owner_provider.dart';
import 'package:mosh/src/state/session_providers.dart';
import 'package:mosh/src/state/voice_call_orchestrator_provider.dart';

import '../../support/message_builders.dart';
import '../../support/native_call_fixture.dart';
import '../../support/pump.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';

void main() {
  testWidgets('a still-rendered cancel button cannot end a replacement call',
      (tester) async {
    var snapshot = TestSnapshots.dm(
        sessionId: 's', outgoingCall: const OutgoingCall(callId: 'first'));
    final bridge = ScriptableBridge();
    final container = ProviderContainer(overrides: [
      gatewayProvider.overrideWithValue(ScriptableGateway()),
      bridgeFacadeProvider.overrideWithValue(bridge),
      activeSessionProvider('s').overrideWith((ref) async => snapshot),
    ]);
    final l = await AppLocalizations.delegate.load(const Locale('en'));
    await pumpScreen(
        tester, Scaffold(body: VoiceCallLayer(sessionId: 's', l: l)),
        container: container, settle: false);
    await tester.pump();
    final old = tester.widget<CallView>(find.byType(CallView));
    snapshot = TestSnapshots.dm(
        sessionId: 's', outgoingCall: const OutgoingCall(callId: 'second'));
    container.invalidate(activeSessionProvider('s'));
    await container.read(activeSessionProvider('s').future);
    expect(container.read(voiceCallOrchestratorProvider('s')).dialog.callId,
        'second');
    old.onAction(CallViewAction.end);
    await tester.pump();
    expect(bridge.countOf(BridgeMethod.callEnd), 0);
    await tester.tap(find.byTooltip('Cancel call'));
    await tester.pump();
    expect(
        bridge.lastCall(BridgeMethod.callEnd)!.arg<String>('callId'), 'second');
    await tester.pumpWidget(const SizedBox.shrink());
    container.dispose();
    await tester.pump();
  });

  testWidgets('a still-rendered mute button cannot mute a replacement call',
      (tester) async {
    final (:gateway, bridge: _, :container) = await _activeCall(tester);
    final old = tester.widget<CallView>(find.byType(CallView));
    gateway.seedSessions([
      TestSnapshots.dm(
          sessionId: 's', activeCall: TestCalls.active(callId: 'second'))
    ]);
    container.invalidate(conversationListProvider(ConversationKind.dm));
    await tester.pump(const Duration(milliseconds: 50));

    old.onAction(CallViewAction.mute);
    await tester.pump(const Duration(milliseconds: 10));

    expect(container.read(voiceCallOrchestratorProvider('s')).muted, isFalse);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('a mute pressed while the call hangs up does nothing',
      (tester) async {
    final (gateway: _, :bridge, :container) = await _activeCall(tester);
    bridge.hold(BridgeMethod.callEnd);
    await tester.tap(find.byTooltip('Hang up'));
    await tester.pump();

    tester
        .widget<CallView>(find.byType(CallView))
        .onAction(CallViewAction.mute);
    await tester.pump(const Duration(milliseconds: 10));

    expect(container.read(voiceCallOrchestratorProvider('s')).muted, isFalse);
    bridge.release(BridgeMethod.callEnd);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}

/// The layer of session 's' over its active call 'first', with the native
/// media the microphone belongs to.
Future<
    ({
      ScriptableGateway gateway,
      ScriptableBridge bridge,
      ProviderContainer container
    })> _activeCall(WidgetTester tester) async {
  mockCallVideoPlugin(tester);
  final gateway = ScriptableGateway()
    ..seedSessions([
      TestSnapshots.dm(
          sessionId: 's', activeCall: TestCalls.active(callId: 'first'))
    ]);
  final bridge = ScriptableBridge(conversations: gateway.conversations)
    ..seedNativeCallSnapshot(
        nativeCallSnapshot(sessionId: 's', callId: 'first', microphone: true));
  final media = NativeCallOwner(bridge, () async => true);
  final container = ProviderContainer(overrides: [
    gatewayProvider.overrideWithValue(gateway),
    bridgeFacadeProvider.overrideWithValue(bridge),
    nativeCallOwnerProvider.overrideWithValue(media),
  ]);
  addTearDown(container.dispose);
  final l = await AppLocalizations.delegate.load(const Locale('en'));
  await pumpScreen(
      tester,
      ReleasesCallMedia(
          media: media,
          child: Scaffold(body: VoiceCallLayer(sessionId: 's', l: l))),
      container: container,
      settle: false);
  await tester.pump(const Duration(milliseconds: 50));
  return (gateway: gateway, bridge: bridge, container: container);
}
