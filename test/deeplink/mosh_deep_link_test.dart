// S2-3: intake test for the `mosh://` deep-link -> /join wiring.
//
// The intake subscribes to a Stream<Uri> and, for each `mosh://` URI,
// navigates appRouter to /join with the raw URI string as `extra`; the /join
// route builder forwards `extra` to InvitePasteScreen.initialInviteUri, so
// the field arrives pre-pasted and live detection runs on it.
//
// Under `flutter test` there is no Windows app_links plugin, so we exercise
// the intake through its single test seam: startMoshDeepLinkIntake accepts an
// optional `linkStream`. We inject a StreamController<Uri> and push URIs
// through it, then assert the app (pumped via MoshApp, which owns appRouter)
// navigates to /join with the field pre-filled.
//
// Two journeys:
//   1. warm link: URI arrives AFTER the first frame (router ready) -> direct
//      appRouter.go(/join); the field is pre-pasted and the detection badge
//      reads "Private chat invite detected".
//   2. cold-start replay: a `mosh://` URI arrives BEFORE the first frame
//      (router not ready) -> it is buffered and replayed on the first frame;
//      after pumping, the app is on /join with the field pre-filled.
// Which links count and when one is held are JoinLinkGate's cases; the
// scheme check runs once more through the intake, without the app.
import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/main.dart';
import 'package:mosh/src/features/onboarding/start/start_menu.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/deeplink/mosh_deep_link.dart';

import 'join_link_gate_cases.dart' as join_link_gate;

const _inviteUri = 'mosh://invite?mesh=7x9v&session=drift-41#fp=91A4-D2C8-77B0';

void main() {
  group('JoinLinkGate', join_link_gate.main);

  // Pump MoshApp (which mounts appRouter) inside a ProviderScope, matching
  // the production widget tree. appRouter is a process-global GoRouter, so a
  // go() issued by the intake shows up on the next pump of MoshApp.
  Future<ProviderContainer> pumpApp(WidgetTester tester) async {
    final container = ProviderContainer();
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MoshApp(),
      ),
    );
    await tester.pumpAndSettle();
    return container;
  }

  setUp(() {
    // The intake's gate (router-ready flag and held link) is process-global
    // (intentionally: the cold-start replay must survive across the gap
    // between startMoshDeepLinkIntake() and the first frame). Reset them so
    // each test starts from a known state.
    resetMoshDeepLinkIntakeStateForTest();
    // appRouter is also process-global: a go(/join) issued in one test would
    // leave the next test's fresh MoshApp on /join. Reset to the home route
    // before each test pumps the app.
    appRouter.go(AppRoutes.sessions);
  });

  testWidgets('warm mosh:// link navigates to /join with the field pre-filled',
      (tester) async {
    final controller = StreamController<Uri>();
    addTearDown(controller.close);
    final intake = startMoshDeepLinkIntake(linkStream: controller.stream);
    addTearDown(intake.dispose);

    await pumpApp(tester);
    // Sanity: we start on the home shell with its start menu.
    expect(find.byType(StartMenu), findsOneWidget);

    // Warm link: emit AFTER the first frame, so the router is ready and the
    // intake calls appRouter.go(/join) directly from the listener.
    controller.add(Uri.parse(_inviteUri));
    await tester.pumpAndSettle();

    // We are now on /join: its AppBar title is "Join with a link".
    expect(find.text('Join with a link'), findsOneWidget);

    // The field is pre-pasted with the deep-link URI and live detection has
    // run on it, so the badge reads the dm-detected message.
    expect(find.text(_inviteUri), findsOneWidget);
    expect(find.text('Private chat invite detected'), findsOneWidget);
  });

  testWidgets('a contact link opens /join recognised as a contact address',
      (tester) async {
    const contactUri = 'mosh://contact/AQBhbmlh';
    final controller = StreamController<Uri>();
    addTearDown(controller.close);
    final intake = startMoshDeepLinkIntake(linkStream: controller.stream);
    addTearDown(intake.dispose);
    await pumpApp(tester);

    controller.add(Uri.parse(contactUri));
    await tester.pumpAndSettle();

    expect(find.text(contactUri), findsOneWidget);
    expect(find.text('Contact address detected'), findsOneWidget);
  });

  // The intake alone, without the app: a link the gate turns away does not
  // reach the router.
  testWidgets('non-mosh scheme is ignored (ADR 0015 single scheme)',
      (tester) async {
    final controller = StreamController<Uri>();
    addTearDown(controller.close);
    final intake = startMoshDeepLinkIntake(linkStream: controller.stream);
    addTearDown(intake.dispose);
    await tester.pumpWidget(const SizedBox());

    controller.add(Uri.parse('https://example.com/invite'));
    await tester.pump();

    expect(
        appRouter.routeInformationProvider.value.uri.path, AppRoutes.sessions);
  });

  testWidgets('cold-start mosh:// link is replayed on the first frame',
      (tester) async {
    final controller = StreamController<Uri>();
    addTearDown(controller.close);
    final intake = startMoshDeepLinkIntake(linkStream: controller.stream);
    addTearDown(intake.dispose);

    // Emit the cold-start link BEFORE pumping the app: the router is not yet
    // mounted, so the intake's JoinLinkGate holds it. (The post-frame
    // callback that marks the router ready is registered on this same
    // intake, but only fires once a frame is pumped.)
    controller.add(Uri.parse(_inviteUri));

    // Pump the app: the first frame runs the post-frame callback, which marks
    // the router ready and replays the held URI via appRouter.go(/join).
    final container = ProviderContainer();
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MoshApp(),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Join with a link'), findsOneWidget);
    expect(find.text(_inviteUri), findsOneWidget);
    expect(find.text('Private chat invite detected'), findsOneWidget);
  });
}
