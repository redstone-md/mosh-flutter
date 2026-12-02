// Mount the real app routes; screen-only tests need not load this graph.
import 'package:mosh/src/app/mosh_theme.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/lock/app_lock_route_observer.dart';
import 'package:mosh/src/features/shared/toasts/toast_host.dart';
import 'package:mosh/src/routing/app_router.dart';

import 'pump_scope.dart';

/// Mounts the app's routes at [location] and settles.
///
/// Use this when the screen navigates: the routes come from [appRouter],
/// so `context.go(...)` lands on the same screens the app ships. The
/// router is returned so a test can read where it ended up; it is a fresh
/// one per pump, so tests do not leak a location into each other.
/// Remounting replaces the widget tree but retains a caller-owned [container].
/// [observers] watch the root navigator beside the app's lock observer.
/// The helper disposes each returned router at test teardown.
Future<GoRouter> pumpRoute(
  WidgetTester tester,
  String location, {
  List<Override> overrides = const [],
  ProviderContainer? container,
  bool settle = true,
  TransitionBuilder? builder,
  List<NavigatorObserver> observers = const [],
}) async {
  // The production lock observer can belong to only one live Navigator.
  await tester.pumpWidget(const SizedBox.shrink());
  appLockRouteObserver.setLocked(false);
  final router = GoRouter(
    initialLocation: location,
    observers: [appLockRouteObserver, ...observers],
    routes: appRouter.configuration.routes,
  );
  addTearDown(() async {
    await tester.pumpWidget(const SizedBox.shrink());
    router.dispose();
    appLockRouteObserver.setLocked(false);
  });
  await pumpScopedApp(
    tester,
    MaterialApp.router(
      theme: buildMoshTheme(),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      routerConfig: router,
      builder: (context, child) =>
          ToastHost(child: builder?.call(context, child) ?? child!),
    ),
    overrides: overrides,
    container: container,
    settle: settle,
  );
  return router;
}
