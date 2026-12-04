// S4.5: widget test for the Invite Paste screen. Pumps it in a ProviderScope
// + localized MaterialApp.router (the step's Back button uses context.go),
// drives live detection, and asserts:
//   - the step title + body render,
//   - the 3-state detection badge (neutral / ok / bad) flips with input,
//   - the Connect button is enabled for every detected kind (dm + group +
//     org -- all three have a wired Gateway seam),
//   - tapping Connect on a DM invite calls bridge.acceptInvite and lands on
//     the new DM,
//   - tapping Connect on a group invite calls bridge.joinGroup and
//     navigates to the group screen,
//   - tapping Connect on an org bundle calls bridge.joinOrg and navigates
//     to the sessions list (orgs are a container, not a chat).
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/rust/api/conversation_bridge.dart'
    show ConversationBridgeError, ConversationBridgeErrorKind;
import 'package:mosh/src/features/sessions/sessions_screen.dart';
import 'package:mosh/src/features/conversation/dm_screen.dart';
import 'package:mosh/src/features/conversation/group_screen.dart';
import 'package:mosh/src/features/invite_paste/invite_paste_screen.dart';
import 'package:mosh/src/features/onboarding/join_preview.dart';
import 'package:mosh/src/features/onboarding/link_joiner.dart'
    show InPersonLink;
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart'
    show AcceptInviteRequest;
import 'package:mosh/src/features/onboarding/start/start_menu.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/gateway/bridge_facade.dart' show BridgeFacade;
import 'package:mosh/src/state/gateway_provider.dart'
    show bridgeFacadeProvider, gatewayProvider;
import '../../support/pump_route.dart';

void main() {
  Future<void> pumpPasteStep(
    WidgetTester tester,
    BridgeFacade bridge, {
    String initialLocation = AppRoutes.join,
  }) {
    _tallView(tester);
    return pumpRoute(tester, initialLocation,
        overrides: [bridgeFacadeProvider.overrideWithValue(bridge)]);
  }

  testWidgets('renders the step title and a neutral preview on empty',
      (tester) async {
    await pumpPasteStep(tester, ScriptableBridge());

    expect(find.text('Join with a link'), findsOneWidget);
    // The body paragraph renders.
    expect(find.textContaining('Paste a mosh:// invite link'), findsOneWidget);
    // Empty -> neutral badge: the "waiting" label, Connect disabled
    // (onPressed null).
    expect(find.text('Waiting for a mosh:// link…'), findsOneWidget);
    expect(tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
        isNull);
  });

  testWidgets('dm detection shows the ok badge and enables Connect',
      (tester) async {
    final semantics = tester.ensureSemantics();
    try {
      await pumpPasteStep(tester, ScriptableBridge());

      await tester.enterText(find.byType(TextField),
          'mosh://invite?mesh=7x9v&session=drift-41#fp=91A4-D2C8-77B0');
      await tester.pump();
      // ok badge: the "private chat invite detected" label.
      expect(find.text('Private chat invite detected'), findsOneWidget);
      expect(find.text('Opens a private chat with the person who sent it.'),
          findsOneWidget);
      // A recognised link is a quiet note, and a screen reader still hears it.
      expect(
          tester
              .getSemantics(find.byType(JoinPreview))
              .flagsCollection
              .isLiveRegion,
          isTrue);
      // DM -> Connect enabled.
      expect(tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
          isNotNull);
    } finally {
      semantics.dispose();
    }
  });

  testWidgets('unknown detection shows the bad badge and disables Connect',
      (tester) async {
    await pumpPasteStep(tester, ScriptableBridge());

    await tester.enterText(find.byType(TextField), 'garbage');
    await tester.pump();
    // bad badge: the canonical "bad" label, Connect disabled.
    expect(
        find.text('That does not look like a mosh:// invite'), findsOneWidget);
    expect(tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
        isNull);
  });

  testWidgets(
      'group detection shows the ok badge and ENABLES Connect; tapping navigates to the group screen',
      (tester) async {
    final bridge = ScriptableBridge();
    await pumpPasteStep(tester, bridge);

    // Valid group invite (mosh://group, 32-hex fingerprint).
    await tester.enterText(find.byType(TextField),
        'mosh://group?mesh=7x9v&group=drift-team#fp=91A4D2C877B091A4D2C877B091A4D2C8');
    await tester.pump();
    // ok badge: the "group invite detected" label (group is a detected
    // kind, so the badge is green/ok).
    expect(find.text('Group invite detected'), findsOneWidget);
    // The link names no group, and the preview says so.
    expect(find.text('The link carries no group name.'), findsOneWidget);
    // group join is wired (slice-3 seam): Connect is ENABLED.
    expect(tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
        isNotNull);
    // Tapping Connect calls the bridge's joinGroup (canned GroupSnapshot with
    // groupId parsed from the invite URI's `group=` param) and navigates to
    // the group screen.
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();
    expect(find.byType(GroupScreen), findsOneWidget);
    expect(find.byType(InvitePasteScreen), findsNothing);
    expect(bridge.countOf(BridgeMethod.listGroups), 2);
  });

  testWidgets(
      'org detection shows the ok badge and ENABLES Connect; tapping navigates to the sessions list',
      (tester) async {
    final bridge = ScriptableBridge();
    await pumpPasteStep(tester, bridge);

    // Valid org bundle: mosh://org + mesh= + name= + #org=<64 hex>.
    await tester.enterText(
        find.byType(TextField),
        'mosh://org?mesh=7x9v&name=drift-collective#org='
        '91a4d2c877b091a4d2c877b091a4d2c877b091a4d2c877b091a4d2c877b091a4');
    await tester.pump();
    // ok badge: the "Organization invite detected" label.
    expect(find.text('Organization invite detected'), findsOneWidget);
    // The preview shows the name the bundle carries.
    expect(find.text('drift-collective'), findsOneWidget);
    // org join is wired (slice-3 seam): Connect is ENABLED.
    expect(tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
        isNotNull);
    // Tapping Connect calls the bridge's joinOrg (canned OrgSnapshot). There
    // is no dedicated org screen (orgs are a container, not a chat), so the
    // join refreshes the orgs list and lands the user back on the sessions
    // rail (AppRoutes.sessions).
    await tester.tap(find.byType(FilledButton));
    // The joined organisation waits for its roster with a spinner, so the
    // list never settles: the route change gets its time instead.
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(SessionsScreen), findsOneWidget);
    expect(find.byType(InvitePasteScreen), findsNothing);
    expect(bridge.countOf(BridgeMethod.listOrgs), 2);
  });

  testWidgets('a failed group join does not refresh groups or navigate',
      (tester) async {
    const message = 'Group runtime offline';
    final bridge = ScriptableBridge()
      ..failAlways(BridgeMethod.joinGroup, error: message);
    await pumpPasteStep(tester, bridge);

    await tester.enterText(find.byType(TextField),
        'mosh://group?mesh=7x9v&group=drift-team#fp=91A4D2C877B091A4D2C877B091A4D2C8');
    await tester.pump();
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();

    expect(find.text(message), findsOneWidget);
    expect(find.byType(InvitePasteScreen), findsOneWidget);
    expect(bridge.countOf(BridgeMethod.listGroups), 0);
  });

  testWidgets('a failed org join does not refresh orgs or navigate',
      (tester) async {
    const message = 'Org runtime offline';
    final bridge = ScriptableBridge()
      ..failAlways(BridgeMethod.joinOrg, error: message);
    await pumpPasteStep(tester, bridge);

    await tester.enterText(
        find.byType(TextField),
        'mosh://org?mesh=7x9v&name=drift-collective#org='
        '91a4d2c877b091a4d2c877b091a4d2c877b091a4d2c877b091a4d2c877b091a4');
    await tester.pump();
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();

    expect(find.text(message), findsOneWidget);
    expect(find.byType(InvitePasteScreen), findsOneWidget);
    expect(bridge.countOf(BridgeMethod.listOrgs), 0);
  });

  testWidgets('tapping Connect on a DM invite accepts it and opens the DM',
      (tester) async {
    // The accepted session lands on DmScreen, which polls the gateway, so
    // both doubles share one runtime.
    final gateway = ScriptableGateway();
    final bridge = ScriptableBridge(conversations: gateway.conversations);
    _tallView(tester);
    await pumpRoute(tester, AppRoutes.join, overrides: [
      bridgeFacadeProvider.overrideWithValue(bridge),
      gatewayProvider.overrideWithValue(gateway),
    ]);

    await tester.enterText(find.byType(TextField),
        'mosh://invite?mesh=7x9v&session=drift-41#fp=91A4-D2C8-77B0');
    await tester.pump();
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();

    expect(bridge.countOf(BridgeMethod.acceptInvite), 1);
    expect(find.byType(DmScreen), findsOneWidget);
    expect(find.byType(InvitePasteScreen), findsNothing);
  });

  // A link the camera read off the other person's screen makes a trusted
  // contact (MOSH-175); once the field is edited it is just typed text.
  for (final (edited, trusted) in [(false, true), (true, false)]) {
    testWidgets('a scanned link joins in person unless edited: $edited',
        (tester) async {
      const link = 'mosh://invite?mesh=7x9v&session=drift-41#fp=91A4-D2C8-77B0';
      final gateway = ScriptableGateway();
      final bridge = ScriptableBridge(conversations: gateway.conversations);
      _tallView(tester);
      final router = await pumpRoute(tester, AppRoutes.chat, overrides: [
        bridgeFacadeProvider.overrideWithValue(bridge),
        gatewayProvider.overrideWithValue(gateway),
      ]);
      router.go(AppRoutes.join, extra: const InPersonLink(link));
      await tester.pumpAndSettle();
      if (edited) {
        await tester.enterText(
            find.byType(TextField), link.replaceFirst('drift-41', 'drift-42'));
        await tester.pump();
      }

      await tester.tap(find.byType(FilledButton));
      await tester.pumpAndSettle();

      final request = bridge
          .argValues<AcceptInviteRequest>(BridgeMethod.acceptInvite, 'request')
          .single;
      expect(request.inPerson, trusted);
    });
  }

  testWidgets('a DM accepted after leaving the step still joins the list',
      (tester) async {
    final gateway = ScriptableGateway();
    final bridge = ScriptableBridge(conversations: gateway.conversations)
      ..hold(BridgeMethod.acceptInvite);
    _tallView(tester);
    final router = await pumpRoute(tester, AppRoutes.join, overrides: [
      bridgeFacadeProvider.overrideWithValue(bridge),
      gatewayProvider.overrideWithValue(gateway),
    ]);
    await tester.enterText(find.byType(TextField),
        'mosh://invite?mesh=7x9v&session=drift-41#fp=91A4-D2C8-77B0');
    await tester.pump();
    await tester.tap(find.byType(FilledButton));
    await tester.pump();
    router.go(AppRoutes.chat);
    await tester.pumpAndSettle();
    expect(find.byType(InvitePasteScreen), findsNothing);
    final reads = bridge.countOf(BridgeMethod.listSessions);

    bridge.release(BridgeMethod.acceptInvite);
    await tester.pumpAndSettle();
    expect(bridge.countOf(BridgeMethod.listSessions), reads + 1);
  });

  // The bridge throws the generated ConversationBridgeError (ticket 17); the
  // step words the inline error by its kind. `invalidInput` is the one kind
  // that keeps the runtime's detail, because "fix the paste" needs it.
  testWidgets('a rejected paste is worded by the bridge error\'s kind',
      (tester) async {
    const error = ConversationBridgeError(
      kind: ConversationBridgeErrorKind.invalidInput,
      message: 'invite fingerprint does not match',
    );
    final bridge = ScriptableBridge()
      ..failAlways(BridgeMethod.acceptInvite, error: error);
    await pumpPasteStep(tester, bridge);

    await tester.enterText(find.byType(TextField),
        'mosh://invite?mesh=7x9v&session=drift-41#fp=91A4-D2C8-77B0');
    await tester.pump();
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();

    final l =
        AppLocalizations.of(tester.element(find.byType(InvitePasteScreen)))!;
    expect(find.text(l.chatActionErrorInvalidInput(error.message)),
        findsOneWidget);
    expect(find.text(error.message), findsNothing);
    expect(find.byType(InvitePasteScreen), findsOneWidget);
  });

  testWidgets('a failed DM accept does not refresh sessions', (tester) async {
    const message = 'DM runtime offline';
    final bridge = ScriptableBridge()
      ..failAlways(BridgeMethod.acceptInvite, error: message);
    await pumpPasteStep(tester, bridge);
    final initialReads = bridge.countOf(BridgeMethod.listSessions);

    await tester.enterText(find.byType(TextField),
        'mosh://invite?mesh=7x9v&session=drift-41#fp=91A4-D2C8-77B0');
    await tester.pump();
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();

    expect(find.text(message), findsOneWidget);
    expect(find.byType(InvitePasteScreen), findsOneWidget);
    expect(bridge.countOf(BridgeMethod.listSessions), initialReads);
  });

  testWidgets('Back returns to the start menu', (tester) async {
    await pumpPasteStep(tester, ScriptableBridge());

    // The frame's Back affordance reads the localized "Back" label.
    expect(find.text('Back'), findsOneWidget);
    await tester.tap(find.text('Back'));
    await tester.pumpAndSettle();

    // Back opens the chat pane's start menu.
    expect(find.byType(StartMenu), findsOneWidget);
    expect(find.byType(InvitePasteScreen), findsNothing);
  });

  testWidgets('a group link shows the group name it carries', (tester) async {
    await pumpPasteStep(tester, ScriptableBridge());

    await tester.enterText(find.byType(TextField),
        'mosh://group?mesh=7x9v&group=drift-team&name=Design#fp=91A4D2C877B091A4D2C877B091A4D2C8');
    await tester.pump();
    expect(find.text('Group invite detected'), findsOneWidget);
    expect(find.text('Design'), findsOneWidget);

    // Another group link: same kind, new name.
    await tester.enterText(find.byType(TextField),
        'mosh://group?mesh=7x9v&group=drift-team&name=Sales#fp=91A4D2C877B091A4D2C877B091A4D2C8');
    await tester.pump();
    expect(find.text('Sales'), findsOneWidget);
    expect(find.text('Design'), findsNothing);
  });

  testWidgets(
      'group detection badge stays ok and Connect stays enabled across edits',
      (tester) async {
    await pumpPasteStep(tester, ScriptableBridge());

    // Start empty (neutral), enter a group (ok badge, ENABLED Connect),
    // then garbage (bad badge, disabled Connect).
    expect(find.text('Waiting for a mosh:// link…'), findsOneWidget);

    await tester.enterText(find.byType(TextField),
        'mosh://group?mesh=7x9v&group=drift-team#fp=91A4D2C877B091A4D2C877B091A4D2C8');
    await tester.pump();
    expect(find.text('Group invite detected'), findsOneWidget);
    // group join is wired (slice-3): Connect is ENABLED for group.
    expect(tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
        isNotNull);

    await tester.enterText(find.byType(TextField), 'garbage');
    await tester.pump();
    expect(
        find.text('That does not look like a mosh:// invite'), findsOneWidget);
    expect(tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
        isNull);

    // Back to a DM invite: ok badge, Connect enabled again.
    await tester.enterText(find.byType(TextField),
        'mosh://invite?mesh=7x9v&session=drift-41#fp=91A4-D2C8-77B0');
    await tester.pump();
    expect(find.text('Private chat invite detected'), findsOneWidget);
    expect(tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
        isNotNull);
  });
}

/// Tall enough that the whole step, Connect included, is on screen.
void _tallView(WidgetTester tester) {
  tester.view
    ..physicalSize = const Size(1000, 1100)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}
