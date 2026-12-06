// A public channel's header says when everyone in it sees the user's IP, as
// the core reports it: with "always anonymous" off the channel runs on
// direct connections, and with it on the channel is off them (ADR 0059).
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import '../../support/message_builders.dart';
import '../../support/pump_route.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';

const _channel = 'lobby';

void main() {
  late ScriptableGateway gateway;
  late ScriptableBridge bridge;

  setUp(() {
    gateway = ScriptableGateway()
      ..seedChannels([
        TestSnapshots.channel(
            name: _channel, deviceFingerprint: 'fp-me', messages: const [])
      ]);
    bridge = ScriptableBridge(conversations: gateway.conversations);
  });

  Future<void> pumpChannel(WidgetTester tester) async {
    tester.view
      ..physicalSize = const Size(1280, 1100)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await pumpRoute(tester, AppRoutes.channelFor(_channel),
        overrides: [
          bridgeFacadeProvider.overrideWithValue(bridge),
          gatewayProvider.overrideWithValue(gateway),
        ],
        builder: (context, child) => Localizations.override(
            context: context, locale: const Locale('ru'), child: child));
  }

  Finder header(String line) =>
      find.descendant(of: find.byType(AppBar), matching: find.text(line));

  testWidgets('a channel on direct connections says members see the IP',
      (tester) async {
    await pumpChannel(tester);

    expect(
        header('Публичный канал, без шифрования, напрямую, участники видят IP'),
        findsOneWidget);
  });

  testWidgets('a channel the core keeps off Moss claims no path',
      (tester) async {
    gateway.seedChannels([
      TestSnapshots.channel(
          name: _channel,
          deviceFingerprint: 'fp-me',
          messages: const [],
          anonymous: true)
    ]);
    await pumpChannel(tester);

    expect(header('Публичный канал, без шифрования'), findsOneWidget);
  });
}
