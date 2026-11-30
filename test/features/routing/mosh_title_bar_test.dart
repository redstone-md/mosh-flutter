// The desktop titlebar: the mark in the palette's colours, the Peer status
// button as keyboard and screen readers meet it, and the bar and its
// StatePill at narrow widths and large text sizes.
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/app/mosh_mark.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors, buildMoshTheme;
import 'package:mosh/src/features/shared/focus_ring.dart';
import 'package:mosh/src/features/conversation/active_peer_status_drawer.dart';
import 'package:mosh/src/routing/mosh_title_bar.dart';
import 'package:mosh/src/state/active_conversation_key_provider.dart';
import 'package:mosh/src/state/gateway_provider.dart';

import '../../support/pump.dart';
import '../../support/scriptable_gateway.dart';
import '../../support/scriptable_bridge.dart';
import 'shell_harness.dart';
import 'state_pill_content_cases.dart' as state_pill_content;
import 'title_bar_fit_cases.dart' as title_bar_fit;

/// Pumps the titlebar alone, [width] wide, with a DM with Alice open so the
/// bar carries its StatePill. The rest of the shell is left out: this file
/// pins the bar, not the panes below it.
Future<void> _pumpBar(WidgetTester tester,
    {double width = 1200,
    ScriptableGateway? gateway,
    bool settle = true,
    MoshColors colors = MoshColors.dark,
    VoidCallback? onOpenPeerStatus}) async {
  tester.view.physicalSize = Size(width, 700);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  final gw = (gateway ?? ScriptableGateway())
    ..seedSessions([shellSession(sessionId: 'alice-1', peer: 'Alice')]);
  await pumpScreen(
    tester,
    Theme(
      data: buildMoshTheme(colors),
      child: Scaffold(
        body: Column(
          children: [MoshTitleBar(onOpenPeerStatus: onOpenPeerStatus ?? () {})],
        ),
      ),
    ),
    overrides: [
      gatewayProvider.overrideWithValue(gw),
      activeConversationProvider
          .overrideWithValue(ActiveConversation.parse('dm:alice-1')),
    ],
    settle: settle,
  );
}

void _scaleText(WidgetTester tester, double factor, {Locale? locale}) {
  tester.platformDispatcher.textScaleFactorTestValue = factor;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  if (locale != null) {
    tester.platformDispatcher.localesTestValue = [locale];
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
  }
}

Finder _inTitleBar(Finder matching) =>
    find.descendant(of: find.byType(MoshTitleBar), matching: matching);

void main() {
  group('state_pill_content', state_pill_content.main);
  group('title_bar_fit', title_bar_fit.main);

  for (final (palette, colors) in [
    ('dark', MoshColors.dark),
    ('light', MoshColors.light)
  ]) {
    testWidgets(
        'the mark is drawn in the $palette palette\'s primary container',
        (tester) async {
      await _pumpBar(tester, colors: colors);
      expect(
          find.descendant(
              of: find.byType(MoshMark), matching: find.byType(CustomPaint)),
          paints
            ..rrect(color: colors.primaryContainer)
            ..path(color: colors.onPrimaryContainer)
            ..circle(color: colors.onPrimaryContainer));
    });
  }

  testWidgets('pending selected snapshot reports unknown, then its real state',
      (tester) async {
    final gateway = ScriptableGateway()..hold(GatewayMethod.poll);
    await _pumpBar(tester, gateway: gateway, settle: false);
    await tester.pump();
    expect(find.text('unknown'), findsOneWidget);
    gateway.release(GatewayMethod.poll);
    await tester.pumpAndSettle();
    expect(find.text('Connected'), findsOneWidget);
  });

  testWidgets('diagnostic refresh stays disabled during its snapshot request',
      (tester) async {
    final gateway = ScriptableGateway()
      ..seedSessions([shellSession(sessionId: 'alice-1', peer: 'Alice')]);
    await pumpScreen(
        tester,
        Scaffold(
            body: Column(children: [
          MoshTitleBar(onOpenPeerStatus: () {}),
          Expanded(child: ActivePeerStatusDrawer(onClose: () {})),
        ])),
        overrides: [
          gatewayProvider.overrideWithValue(gateway),
          bridgeFacadeProvider.overrideWithValue(
              ScriptableBridge(conversations: gateway.conversations)),
          activeConversationProvider
              .overrideWithValue(ActiveConversation.parse('dm:alice-1')),
        ]);
    gateway.hold(GatewayMethod.poll);
    await tester.tap(find.byTooltip('Refresh status'));
    await tester.pump();
    await tester.pump();
    final button = find.ancestor(
        of: find.byTooltip('Refresh status'),
        matching: find.byType(IconButton));
    expect(tester.widget<IconButton>(button).onPressed, isNull);
    gateway.release(GatewayMethod.poll);
    await tester.pumpAndSettle();
    expect(tester.widget<IconButton>(button).onPressed, isNotNull);
  });

  testWidgets('narrow titlebar keeps actions and hides the product name',
      (tester) async {
    await _pumpBar(tester, width: 320);
    expect(find.text('MOSH'), findsNothing);
    expect(find.byTooltip('Connection status'), findsOneWidget);
    expect(find.byTooltip('Collapse chat list'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('compact Peer status centers its dot inside the tap target',
      (tester) async {
    await _pumpBar(tester, width: 520);

    final pill = find
        .descendant(
            of: find.byType(StatePill), matching: find.byType(Container))
        .first;
    final dot = find.descendant(
        of: find.byType(StatePill),
        matching: find.byWidgetPredicate((widget) =>
            widget is Container &&
            widget.constraints ==
                const BoxConstraints.tightFor(width: 8, height: 8)));
    final target = find.ancestor(
        of: find.byType(StatePill), matching: find.byType(InkWell));

    final pillRect = tester.getRect(pill);
    final dotRect = tester.getRect(dot);
    final targetRect = tester.getRect(target);

    // The surface hugs its content and is round, not a stretched stadium.
    expect(pillRect.width, lessThan(targetRect.width));
    expect(pillRect.width, moreOrLessEquals(pillRect.height, epsilon: 0.01));
    // The dot keeps equal space on both sides of that surface.
    expect(dotRect.left - pillRect.left,
        moreOrLessEquals(pillRect.right - dotRect.right, epsilon: 0.01));
    // The surface is centered in the button it is tapped through.
    expect(pillRect.left - targetRect.left,
        moreOrLessEquals(targetRect.right - pillRect.right, epsilon: 0.01));
    // The button still meets the minimum pointer target, and in the compact
    // state it is exactly that target: the centering must not widen it.
    expect(targetRect.width, moreOrLessEquals(40, epsilon: 0.01));
    expect(targetRect.height, moreOrLessEquals(40, epsilon: 0.01));
  });

  testWidgets('a connected DM lights the pill dot in the success colour',
      (tester) async {
    await _pumpBar(tester);

    final dot = tester.widget<Container>(find.descendant(
        of: find.byType(StatePill),
        matching: find.byWidgetPredicate((widget) =>
            widget is Container && widget.decoration is BoxDecoration)));
    expect((dot.decoration! as BoxDecoration).color, MoshColors.dark.success);
  });

  testWidgets('Peer status is announced once and opens via a semantic action',
      (tester) async {
    final handle = tester.ensureSemantics();
    var opened = false;
    await _pumpBar(tester, onOpenPeerStatus: () => opened = true);

    final button = find.semantics.byLabel('Connection status');
    expect(button, findsOne);
    final node = button.evaluate().single;
    expect(node.getSemanticsData().hasAction(SemanticsAction.tap), isTrue);
    node.owner!.performAction(node.id, SemanticsAction.tap);
    expect(opened, isTrue);
    handle.dispose();
  });

  testWidgets('Tab onto the Peer status button draws the focus ring',
      (tester) async {
    await _pumpBar(tester);
    final ring = _inTitleBar(find.byType(FocusRing));
    expect(ring, findsOneWidget);
    bool ringShown() {
      final box = tester.widget<DecoratedBox>(
          find.descendant(of: ring, matching: find.byType(DecoratedBox)).first);
      final border = (box.decoration as BoxDecoration).border as Border?;
      return border?.top.color == MoshColors.dark.focusRing;
    }

    expect(ringShown(), isFalse);
    for (var i = 0; i < 30 && !ringShown(); i++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
    }
    expect(ringShown(), isTrue);
  });

  testWidgets('581px wide, Russian, text at 200%: the bar does not overflow',
      (tester) async {
    _scaleText(tester, 2.0, locale: const Locale('ru'));
    await _pumpBar(tester, width: 581);

    expect(tester.takeException(), isNull);
    // The Peer status entry and the pill both stay reachable.
    expect(_inTitleBar(find.byTooltip('Статус подключения')), findsOneWidget);
    expect(_inTitleBar(find.byType(StatePill)), findsOneWidget);
  });

  testWidgets('StatePill grows with the text instead of clipping its label',
      (tester) async {
    _scaleText(tester, 2.0);
    await pumpScreen(
      tester,
      const Scaffold(
        body: Center(child: StatePill(state: 'ready', label: 'Connected')),
      ),
    );

    final label = tester.renderObject<RenderParagraph>(find.text('Connected'));
    expect(label.size.height,
        greaterThanOrEqualTo(label.getMinIntrinsicHeight(double.infinity)));
  });
}
