// Header search on desktop and mobile, query lifecycle, and toolbar sizing.
// Snapshot overrides keep these layout tests independent of the native runtime.
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;
import 'package:mosh/src/features/conversation/conversation_tools.dart';
import 'package:mosh/src/features/conversation/dm_screen.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';
import 'package:mosh/src/state/session_providers.dart';
import '../../support/message_builders.dart';
import '../../support/pump.dart';

SessionSnapshot _snapshot({required String sessionId}) => TestSnapshots.dm(
      sessionId: sessionId,
      peerDisplayName: 'peer',
    );

// Every session id these tests pump. Overriding ALL of them up
// front (and reusing the same override list across every pump) keeps the
// ProviderScope's override set stable across re-pumps -- Riverpod throws
// "Tried to update the override of a provider that was not overridden
// before" if the override key set changes between pumpWidget calls, so the
// set must be identical on every re-pump.
const _allSessionIds = [
  'sess-a',
  'sess-b',
  'sess-desktop',
  'sess-h',
  'sess-mobile',
  'search-a',
  'search-b',
  'search-close',
];

// Pumps DmScreen in a window of the given width, so both the breakpoint and
// the bar's own width are the test's. Re-pumping with a new [sessionId]
// reuses the DmScreen element (same widget type) so `didUpdateWidget` fires
// -- the path the sessionId-reset case exercises.
Future<void> _pumpDm(
  WidgetTester tester, {
  required String sessionId,
  required double width,
}) {
  tester.view
    ..physicalSize = Size(width, 800)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  return pumpScreen(tester, DmScreen(sessionId: sessionId), overrides: [
    for (final id in _allSessionIds)
      activeSessionProvider(id)
          .overrideWith((ref) async => _snapshot(sessionId: id)),
  ]);
}

/// On a phone search opens from the chat menu, not from a button in the bar.
Future<void> _openSearchFromMenu(WidgetTester tester) async {
  await tester.tap(find.byTooltip('More chat actions'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Search messages'));
  await tester.pumpAndSettle();
}

/// The search button of a wide bar, whatever its tooltip says.
final _searchButton = find.widgetWithIcon(IconButton, MoshIcons.search);

void main() {
  testWidgets('desktop width (600): header search opens the desktop tools',
      (tester) async {
    await _pumpDm(tester, sessionId: 'sess-desktop', width: 600);
    // Search stays behind the header button until opened.
    expect(find.byType(ConversationTools), findsNothing);
    await tester.tap(find.byTooltip('Search messages'));
    await tester.pumpAndSettle();
    expect(find.byType(ConversationTools), findsOneWidget);
    expect(find.byType(MobileConversationSearch), findsNothing);
    // While the row is open the button stands on a plate and closes it.
    final plate = tester.widget<Material>(find
        .descendant(of: _searchButton, matching: find.byType(Material))
        .first);
    expect(plate.color, MoshColors.dark.surfaceContainerHighest);
    await tester.tap(find.byTooltip('Close message search'));
    await tester.pumpAndSettle();
    expect(find.byType(ConversationTools), findsNothing);
  });

  testWidgets(
      'mobile width (400): the menu opens MobileConversationSearch, '
      'the bar keeps no search button', (tester) async {
    await _pumpDm(tester, sessionId: 'sess-mobile', width: 400);
    expect(_searchButton, findsNothing);
    expect(find.byType(MobileConversationSearch), findsNothing);

    await _openSearchFromMenu(tester);
    expect(find.byType(MobileConversationSearch), findsOneWidget);
    expect(find.byType(ConversationTools), findsNothing);
  });

  testWidgets('another chat in the same screen opens with its search closed',
      (tester) async {
    await _pumpDm(tester, sessionId: 'sess-a', width: 400);
    await _openSearchFromMenu(tester);
    expect(find.byType(MobileConversationSearch), findsOneWidget);

    // Re-pump with a NEW sessionId (same DmScreen type so the element is
    // reused and `didUpdateWidget` fires). The open mobile search panel
    // must close.
    await _pumpDm(tester, sessionId: 'sess-b', width: 400);
    expect(find.byType(MobileConversationSearch), findsNothing);
  });

  testWidgets('closing message search clears the query before hiding it',
      (tester) async {
    await _pumpDm(tester, sessionId: 'search-close', width: 800);
    await tester.tap(_searchButton);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).first, 'needle');
    await tester.pumpAndSettle();
    expect(
        tester.widget<ConversationTools>(find.byType(ConversationTools)).search,
        'needle');
    await tester.tap(_searchButton);
    await tester.pumpAndSettle();
    await tester.tap(_searchButton);
    await tester.pumpAndSettle();
    expect(
        tester.widget<ConversationTools>(find.byType(ConversationTools)).search,
        '');
  });

  testWidgets('another conversation starts with an empty message search',
      (tester) async {
    await _pumpDm(tester, sessionId: 'search-a', width: 800);
    await tester.tap(_searchButton);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).first, 'needle');
    await _pumpDm(tester, sessionId: 'search-b', width: 800);
    await tester.tap(_searchButton);
    await tester.pumpAndSettle();
    expect(
        tester.widget<ConversationTools>(find.byType(ConversationTools)).search,
        '');
  });

  // Regression (CodeAnt PR #17): Scaffold sizes the appBar slot from the
  // header's preferredSize. A slot shorter than the toolbar clipped it, a
  // taller one left a band of app-bar background above the body.
  testWidgets('app bar slot is the 64px toolbar at both breakpoints',
      (tester) async {
    for (final width in [400.0, 800.0]) {
      await _pumpDm(tester, sessionId: 'sess-h', width: width);
      expect(tester.getRect(find.byType(AppBar).first).height, 64,
          reason: 'slot height at width $width');
      expect(tester.getSize(find.byType(NavigationToolbar).first).height, 64,
          reason: 'toolbar height at width $width');
    }
  });
}
