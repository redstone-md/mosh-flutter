// The words a DM's proven state gets, in both locales, and the header that
// shows them. One state means one label everywhere: the header, the rail
// badge, the title-bar pill and the diagnostics card all go through
// `dm_state.dart`, so this is where the wording is pinned. The header adds
// the transport to a connected chat.
import 'dart:ui';

import 'package:flutter/material.dart' show AppBar;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/dm_state.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import 'package:mosh/src/state/session_providers.dart';

import '../../support/message_builders.dart';
import '../../support/pump_route.dart';
import '../../support/scriptable_gateway.dart';

SessionSnapshot _snapshot({
  required DmSessionState state,
  PeerTransport transport = PeerTransport.none,
}) =>
    TestSnapshots.dm(
      sessionId: 'dm-state-1',
      role: 'alice',
      peerDisplayName: 'juno',
      state: state,
      transport: transport,
      fingerprint: 'fp-peer-1234',
    );

Future<void> _pumpHeader(WidgetTester tester, SessionSnapshot snapshot) =>
    pumpRoute(tester, AppRoutes.dmFor(snapshot.sessionId), overrides: [
      gatewayProvider.overrideWithValue(ScriptableGateway()),
      activeSessionProvider(snapshot.sessionId)
          .overrideWith((ref) async => snapshot),
    ]);

void main() {
  final en = lookupAppLocalizations(const Locale('en'));
  final ru = lookupAppLocalizations(const Locale('ru'));

  group('dmHeaderLine', () {
    test('connected names the transport next to it', () {
      // A direct path shows the contact the user's IP, so it says so.
      expect(
        dmHeaderLine(en, DmSessionState.connected, PeerTransport.direct),
        'Connected, direct, your contact sees your IP',
      );
      expect(
        dmHeaderLine(ru, DmSessionState.connected, PeerTransport.tor),
        'Подключено, через Tor (бета)',
      );
      expect(
        dmHeaderLine(en, DmSessionState.connected, PeerTransport.relayed),
        'Connected, relayed',
      );
      expect(
        dmHeaderLine(ru, DmSessionState.connected, PeerTransport.relayed),
        'Подключено, через реле',
      );
    });

    test('connected with no moss path says the chat rides the mesh', () {
      // Authenticated frames prove the contact while moss lists no row for
      // it: gossip carries the chat through other peers.
      expect(
        dmHeaderLine(en, DmSessionState.connected, PeerTransport.none),
        'Connected, through the mesh',
      );
      expect(
        dmHeaderLine(ru, DmSessionState.connected, PeerTransport.none),
        'Подключено, через сеть',
      );
    });
  });

  group('dmHeaderLine for an anonymous chat', () {
    test('no Tor path is not the mesh: the chat waits', () {
      expect(
        dmHeaderLine(en, DmSessionState.connected, PeerTransport.none,
            anonymous: true),
        'Connected, no path yet',
      );
    });

    test('a failed Tor is said instead of the state', () {
      expect(
        dmHeaderLine(ru, DmSessionState.handshaking, PeerTransport.none,
            anonymous: true, torFailed: true),
        'Tor не запустился, сообщения ждут',
      );
    });
  });

  group('dmStateLabel', () {
    test('one short word per state, both locales', () {
      expect(
          dmStateLabel(en, DmSessionState.pending), 'Waiting for your contact');
      expect(
          dmStateLabel(en, DmSessionState.handshaking), 'Contact is offline');
      expect(dmStateLabel(en, DmSessionState.connected), 'Connected');
      expect(
          dmStateLabel(ru, DmSessionState.handshaking), 'Собеседник не в сети');
    });
  });

  group('dmPillState', () {
    test('only a proven connection reads as ready', () {
      expect(dmPillState(DmSessionState.connected), 'ready');
      expect(dmPillState(DmSessionState.handshaking), 'waiting');
      expect(dmPillState(DmSessionState.pending), 'waiting');
    });
  });

  group('DM header subtitle', () {
    // The words are dmHeaderLine's; this proves the header reads the state.
    // The connected line with its transport is in the phone header test.
    testWidgets('contact is offline', (tester) async {
      await _pumpHeader(tester, _snapshot(state: DmSessionState.handshaking));
      // Scoped to the AppBar: the rail badge shows the same words.
      expect(
        find.descendant(
          of: find.byType(AppBar),
          matching: find.text('Contact is offline'),
        ),
        findsOneWidget,
      );
    });
  });
}
