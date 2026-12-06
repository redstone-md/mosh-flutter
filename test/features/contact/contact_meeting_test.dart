// An in-person meeting through the contact QR (MOSH-173): the dialog names
// whoever scanned it and the code their screen shows, and only a confirmed
// match trusts them. Closing the dialog or a mismatch ends the QR's secret.
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/contact/contact_request_composer.dart';
import 'package:mosh/src/features/device_link/device_link_qr.dart';
import 'package:mosh/src/features/onboarding/chat_create_step.dart';
import 'package:mosh/src/rust/api/contact_address.dart';
import 'package:mosh/src/rust/contact_address/snapshot.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import '../../support/pump.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';

const _link = 'mosh://contact/AQBhbmlh';

ContactRequestSnapshot _request(
        {required bool incoming, String? meetingCode}) =>
    ContactRequestSnapshot(
      requestId: 'r1',
      incoming: incoming,
      name: 'Боря',
      status: incoming
          ? ContactRequestStatus.pending
          : ContactRequestStatus.delivered,
      messages: const [],
      createdMs: BigInt.zero,
      meetingCode: meetingCode,
    );

void main() {
  late ScriptableGateway gateway;
  late ScriptableBridge bridge;

  setUp(() {
    gateway = ScriptableGateway();
    bridge = ScriptableBridge(conversations: gateway.conversations)
      ..contactLink = _link;
  });

  Future<AppLocalizations> openQr(WidgetTester tester) async {
    await pumpScreen(tester, Scaffold(body: ChatCreateStep(onOpened: (_) {})),
        overrides: [
          bridgeFacadeProvider.overrideWithValue(bridge),
          gatewayProvider.overrideWithValue(gateway),
        ]);
    final l = AppLocalizations.of(tester.element(find.byType(ChatCreateStep)))!;
    await tester.tap(find.widgetWithText(OutlinedButton, l.contactAddressQr));
    await tester.pumpAndSettle();
    return l;
  }

  void scanned() {
    bridge
      ..seedContactRequests([_request(incoming: true)])
      ..meetingRequest = 'r1'
      ..contactMeetingState = const ContactMeeting(
          status: ContactMeetingStatus.scanned, name: 'Боря', code: '123 456');
  }

  testWidgets('a matching code accepts the scanner and trusts them',
      (tester) async {
    scanned();
    final l = await openQr(tester);
    expect(find.byType(DeviceLinkQr), findsNothing);
    expect(find.text(l.contactMeetingScanned('Боря')), findsOneWidget);
    expect(find.text('123 456'), findsOneWidget);

    await tester
        .tap(find.widgetWithText(FilledButton, l.contactMeetingConfirm));
    await tester.pumpAndSettle();

    expect(bridge.countOf(BridgeMethod.confirmContactMeeting), 1);
    expect(
        bridge.contactRequests['r1']!.status, ContactRequestStatus.accepting);
    expect(find.text(l.contactAddressQrTitle), findsNothing);
  });

  testWidgets('a scan while the QR is shown brings up the scanner and code',
      (tester) async {
    final l = await openQr(tester);
    expect(find.byType(DeviceLinkQr), findsOneWidget);

    // The request arrives; the next poll of the requests shows it.
    scanned();
    await ProviderScope.containerOf(tester.element(find.byType(ChatCreateStep)))
        .read(contactRequestsProvider.notifier)
        .refresh(background: true);
    await tester.pumpAndSettle();

    expect(find.byType(DeviceLinkQr), findsNothing);
    expect(find.text(l.contactMeetingScanned('Боря')), findsOneWidget);
    expect(find.text('123 456'), findsOneWidget);
  });

  testWidgets('a code that does not match trusts nobody and ends the QR',
      (tester) async {
    scanned();
    final l = await openQr(tester);

    await tester.tap(find.widgetWithText(TextButton, l.contactMeetingDecline));
    await tester.pumpAndSettle();

    expect(bridge.countOf(BridgeMethod.confirmContactMeeting), 0);
    expect(bridge.countOf(BridgeMethod.endContactMeeting), 1);
    expect(bridge.contactRequests['r1']!.status, ContactRequestStatus.pending);
  });

  testWidgets('closing the QR before anyone scans it ends its secret',
      (tester) async {
    final l = await openQr(tester);
    expect(find.byType(DeviceLinkQr), findsOneWidget);
    expect(bridge.countOf(BridgeMethod.endContactMeeting), 0);

    await tester.tap(find.byTooltip(l.dialogClose));
    await tester.pumpAndSettle();

    expect(bridge.countOf(BridgeMethod.endContactMeeting), 1);
  });

  testWidgets('a QR two people scanned says it no longer works',
      (tester) async {
    bridge.contactMeetingState =
        const ContactMeeting(status: ContactMeetingStatus.spoiled);
    final l = await openQr(tester);

    expect(find.text(l.contactMeetingSpoiled), findsOneWidget);
    expect(find.byType(DeviceLinkQr), findsNothing);
    expect(find.text(l.contactMeetingConfirm), findsNothing);
  });

  testWidgets('the scanner sees the code the QR owner compares',
      (tester) async {
    await pumpScreen(
        tester,
        Scaffold(
            body: ContactRequestComposer(
                request: _request(incoming: false, meetingCode: '123 456'),
                onDecided: (_) {})),
        overrides: [bridgeFacadeProvider.overrideWithValue(bridge)]);
    final l = AppLocalizations.of(
        tester.element(find.byType(ContactRequestComposer)))!;

    expect(find.text(l.contactMeetingCode('123 456')), findsOneWidget);
  });
}
