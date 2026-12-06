// The chat header says which path a personal chat really takes (MOSH-175):
// through Tor, marked beta, or direct, where the contact sees the user's IP.
// Trust is given and taken back from the chat menu, and an anonymous chat
// says when Tor failed to start.
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/dm_screen.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport/tor/status.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import '../../support/message_builders.dart';
import '../../support/pump_route.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';

const _chat = 'chat-1';

void main() {
  late ScriptableGateway gateway;
  late ScriptableBridge bridge;

  setUp(() {
    gateway = ScriptableGateway();
    bridge = ScriptableBridge(conversations: gateway.conversations);
  });

  Future<AppLocalizations> pumpChat(WidgetTester tester,
      {required bool trusted,
      bool? anonymous,
      DmSessionState state = DmSessionState.connected,
      PeerTransport transport = PeerTransport.tor}) async {
    tester.view
      ..physicalSize = const Size(1280, 1100)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    gateway.seedSessions([
      TestSnapshots.dm(
          sessionId: _chat,
          peerDisplayName: 'Боря',
          peerAccountId: 'moss-bob',
          state: state,
          transport: transport,
          trusted: trusted,
          anonymous: anonymous)
    ]);
    await pumpRoute(tester, AppRoutes.dmFor(_chat), overrides: [
      bridgeFacadeProvider.overrideWithValue(bridge),
      gatewayProvider.overrideWithValue(gateway),
    ]);
    return AppLocalizations.of(tester.element(find.byType(DmScreen)))!;
  }

  Finder header(String line) =>
      find.descendant(of: find.byType(AppBar), matching: find.text(line));

  Future<void> pick(WidgetTester tester, String action) async {
    await tester.tap(find.byTooltip('More chat actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text(action));
    await tester.pumpAndSettle();
  }

  testWidgets('an untrusted chat over Tor says so, marked beta',
      (tester) async {
    final l = await pumpChat(tester, trusted: false);

    expect(header('${l.stateReady}, ${l.transportTor}'), findsOneWidget);
    expect(l.transportTor, contains('beta'));
  });

  // "Always anonymous", or the contact named untrusted in another chat:
  // the core's route wins over the chat's own trust.
  testWidgets('a trusted chat the core sends through Tor says Tor',
      (tester) async {
    final l = await pumpChat(tester, trusted: true, anonymous: true);

    expect(header('${l.stateReady}, ${l.transportTor}'), findsOneWidget);
  });

  testWidgets('trusting the contact moves the chat to the direct path',
      (tester) async {
    final l =
        await pumpChat(tester, trusted: false, transport: PeerTransport.direct);

    await pick(tester, l.chatTrustContact);

    expect(bridge.argValues<bool>(BridgeMethod.setContactTrusted, 'trusted'),
        [true]);
    expect(
        header('${l.stateReady}, ${l.transportDirectExposed}'), findsOneWidget);

    await pick(tester, l.chatUntrustContact);

    expect(bridge.argValues<bool>(BridgeMethod.setContactTrusted, 'trusted'),
        [true, false]);
  });

  testWidgets('an anonymous chat says Tor did not start', (tester) async {
    bridge.seedTorStatus(
        const TorStatus(phase: TorPhase.failed, failure: 'no network'));
    final l = await pumpChat(tester,
        trusted: false,
        state: DmSessionState.handshaking,
        transport: PeerTransport.none);

    expect(header(l.dmTorFailed), findsOneWidget);
  });

  testWidgets('a trusted chat on the direct path ignores a failed Tor',
      (tester) async {
    bridge.seedTorStatus(
        const TorStatus(phase: TorPhase.failed, failure: 'no network'));
    final l =
        await pumpChat(tester, trusted: true, transport: PeerTransport.direct);

    expect(
        header('${l.stateReady}, ${l.transportDirectExposed}'), findsOneWidget);
  });
}
