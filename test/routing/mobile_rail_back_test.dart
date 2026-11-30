// The chat panes' back control belongs to the phone. On a phone the rail and
// the chat are separate screens, and the new-session pane's header leads back
// to the list: test/features/routing/mosh_shell_test.dart pins that journey
// ("mobile (400x800): Back leaves a step for the menu, then the list"), the
// regression for the mobile dead end. On a desktop both panes are on screen,
// so the pane shows no back control.
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';

import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/sessions/sessions_screen.dart';
import '../support/pump_route.dart';
import '../support/scriptable_gateway.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/state/gateway_provider.dart';

/// A desktop-sized surface: `isMobileBreakpoint` is width <= 580.
const Size _desktop = Size(1280, 800);

/// Mounts the app at the rail on a [size]-shaped surface and hands back
/// the router, so a test can drive navigation the way the rail's buttons do.
Future<GoRouter> _pumpApp(WidgetTester tester, Size size) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);

  return pumpRoute(tester, AppRoutes.sessions,
      overrides: [gatewayProvider.overrideWithValue(ScriptableGateway())]);
}

void main() {
  testWidgets('the desktop chat pane has no back control (the rail is live)',
      (tester) async {
    final router = await _pumpApp(tester, _desktop);
    router.go(AppRoutes.chat);
    await tester.pumpAndSettle();

    // Both panes are mounted side by side, so a back control would be a
    // no-op affordance.
    expect(find.byIcon(MoshIcons.back), findsNothing);
    expect(find.byType(SessionsScreen), findsOneWidget);
  });
}
