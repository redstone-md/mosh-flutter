// Widget contracts for the diagnostics empty state and session details.
// The connected case also protects the group's uppercased label and its
// DiagnosticsRow label and value.
// Relayed, pending/no-peer and offline rows are decided by
// `sessionDetailRows`, tested in diagnostics_rows_cases.dart.
// Mesh, events and channel/group rendering have their own suites.
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/features/diagnostics/diagnostics_sections.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport.dart';
import '../../support/pump.dart';

const String _peerId =
    'cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd';

/// A connected direct session with every field the group reads set.
const _session = SessionSnapshot(
  inviteAvailable: false,
  sessionId: 'sess-1234567890abcdef',
  meshId: 'mesh-1',
  role: 'initiator',
  displayName: 'me',
  peerDisplayName: 'alice',
  state: DmSessionState.connected,
  transport: PeerTransport.direct,
  peerAccountId: _peerId,
  lastConnectOutcome: ConnectOutcome.requested,
  inviteUri: null,
  fingerprint: 'AABB',
  messages: [],
  attachments: [],
  mesh: null,
  events: [],
  pendingCall: null,
  outgoingCall: null,
  activeCall: null,
);

Future<void> _pump(WidgetTester tester, Widget child) => pumpScreen(
    tester, Scaffold(body: SingleChildScrollView(child: Center(child: child))));

void main() {
  group('NoActiveSession', () {
    testWidgets('renders the Session group label + empty-state title + body',
        (tester) async {
      await _pump(tester, const NoActiveSession());
      // The group label "Session" is uppercased.
      expect(find.text('Session'), findsOneWidget);
      // The empty-state title + description.
      expect(find.text('No chat selected'), findsOneWidget);
      expect(
        find.text(
          'Select a private chat, channel, or group to inspect its Moss '
          'network and recent events.',
        ),
        findsOneWidget,
      );
    });
  });

  group('SessionDiagnostics - Conversation details', () {
    testWidgets('a connected direct session renders all 8 rows',
        (tester) async {
      await _pump(tester, const SessionDiagnostics(session: _session));

      expect(find.text('Conversation details'), findsOneWidget);
      expect(find.text('Peer'), findsOneWidget);
      expect(find.text('alice'), findsOneWidget);
      expect(find.text('MLS state'), findsOneWidget);
      expect(find.text('Connected'), findsOneWidget);
      expect(find.text('Transport'), findsOneWidget);
      expect(find.text('direct'), findsOneWidget);
      // The peer id is shortened to its ends.
      expect(find.text('Peer id'), findsOneWidget);
      expect(find.text('cdcdcdcd…cdcd'), findsOneWidget);
      expect(find.text('Last connect'), findsOneWidget);
      expect(find.text('requested, moss is dialing'), findsOneWidget);
      expect(find.text('Role'), findsOneWidget);
      expect(find.text('initiator'), findsOneWidget);
      expect(find.text('Display'), findsOneWidget);
      expect(find.text('me'), findsOneWidget);
      // The id is 20 chars, which is <= 14*2+1=29, so shorten keeps it.
      expect(find.text('Session'), findsOneWidget);
      expect(find.text('sess-1234567890abcdef'), findsOneWidget);
    });
  });
}
