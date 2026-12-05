// A public channel's header says when everyone in it sees the user's IP:
// with "always anonymous" off the channel runs on direct connections, and
// with it on the channel is off them (ADR 0059).
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/channel_screen.dart';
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

  Future<AppLocalizations> pumpChannel(WidgetTester tester) async {
    tester.view
      ..physicalSize = const Size(1280, 1100)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await pumpRoute(tester, AppRoutes.channelFor(_channel), overrides: [
      bridgeFacadeProvider.overrideWithValue(bridge),
      gatewayProvider.overrideWithValue(gateway),
    ]);
    return AppLocalizations.of(tester.element(find.byType(ChannelScreen)))!;
  }

  Finder header(String line) =>
      find.descendant(of: find.byType(AppBar), matching: find.text(line));

  testWidgets('a channel on direct connections says members see the IP',
      (tester) async {
    final l = await pumpChannel(tester);

    expect(l.transportDirectExposedToMembers, 'direct, members see your IP');
    expect(
        header('${l.channelHeaderLine}, ${l.transportDirectExposedToMembers}'),
        findsOneWidget);
  });

  testWidgets('an always anonymous channel claims no path', (tester) async {
    await bridge.setAlwaysAnonymous(enabled: true);
    final l = await pumpChannel(tester);

    expect(header(l.channelHeaderLine), findsOneWidget);
  });
}
