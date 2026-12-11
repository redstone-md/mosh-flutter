// The opener's request composer at the limits a request carries before
// Accept (ADR 0056, "Limits"): 10 texts of at most 2,000 bytes each.
import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/contact/contact_request_composer.dart';
import 'package:mosh/src/features/contact/contact_request_screen.dart';
import 'package:mosh/src/rust/api/contact_address.dart';
import 'package:mosh/src/rust/contact_address/snapshot.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import '../../support/pump.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';

ContactRequestSnapshot _request(int texts) => ContactRequestSnapshot(
      requestId: 'r1',
      incoming: false,
      name: 'Аня',
      status: ContactRequestStatus.delivered,
      messages: [
        for (var index = 0; index < texts; index++)
          ContactRequestMessage(
              messageId: 'm$index',
              body: 'текст $index',
              sentAtMs: BigInt.from(index),
              own: true),
      ],
      createdMs: BigInt.zero,
    );

void main() {
  late ScriptableBridge bridge;

  setUp(() {
    final gateway = ScriptableGateway();
    bridge = ScriptableBridge(conversations: gateway.conversations);
  });

  Future<AppLocalizations> pumpComposer(WidgetTester tester, int texts) async {
    final request = _request(texts);
    bridge.seedContactRequests([request]);
    await pumpScreen(
        tester,
        Scaffold(
            body: ContactRequestComposer(request: request, onDecided: (_) {})),
        overrides: [bridgeFacadeProvider.overrideWithValue(bridge)]);
    return AppLocalizations.of(
        tester.element(find.byType(ContactRequestComposer)))!;
  }

  Future<void> send(WidgetTester tester, String body) async {
    await tester.enterText(find.byType(TextField), body);
    await tester.pump();
    await tester.tap(find.byType(IconButton));
    await tester.pumpAndSettle();
  }

  testWidgets('a text over 2000 bytes is called too long and is not sent',
      (tester) async {
    final l = await pumpComposer(tester, 0);

    await send(tester, 'ж' * 1001);
    expect(find.text(l.contactRequestTextTooLong), findsOneWidget);
    expect(bridge.countOf(BridgeMethod.sendContactRequestText), 0);

    await send(tester, 'ж' * 1000);
    expect(find.text(l.contactRequestTextTooLong), findsNothing);
    expect(bridge.countOf(BridgeMethod.sendContactRequestText), 1);
  });

  testWidgets('after 10 texts the field says more can follow Accept',
      (tester) async {
    final l = await pumpComposer(tester, 10);

    expect(tester.widget<TextField>(find.byType(TextField)).enabled, isFalse);
    expect(find.text(l.contactRequestTextsUsed('Аня')), findsOneWidget);
    await tester.tap(find.byType(IconButton));
    await tester.pumpAndSettle();
    expect(bridge.countOf(BridgeMethod.sendContactRequestText), 0);
  });

  testWidgets('a text the runtime refuses keeps the draft and says why',
      (tester) async {
    final l = await pumpComposer(tester, 0);
    bridge.failNext(BridgeMethod.sendContactRequestText,
        error: const ContactAddressFailure(
            kind: ContactAddressErrorKind.textLimit, message: 'limit'));

    await send(tester, '"' * 1500);
    expect(find.text(l.contactErrorTextLimit), findsOneWidget);
    expect(find.text('"' * 1500), findsOneWidget);
  });

  testWidgets('no second text is sent while one is on its way', (tester) async {
    await pumpComposer(tester, 0);
    final first = Completer<ContactRequestSnapshot>();
    bridge.respondNext(BridgeMethod.sendContactRequestText, first.future);

    await send(tester, 'первый');
    await send(tester, 'второй');
    expect(bridge.countOf(BridgeMethod.sendContactRequestText), 1);

    first.completeError(Exception('offline'));
    await tester.pumpAndSettle();
    expect(find.text('первый'), findsOneWidget,
        reason: 'the failed text is back in the field');
  });

  testWidgets('the keyboard stays up while a text is on its way',
      (tester) async {
    // The whole request screen, so the sent text comes back through the
    // provider and rebuilds the screen as in the app.
    bridge.seedContactRequests([_request(1)]);
    bridge.hold(BridgeMethod.sendContactRequestText);
    await pumpScreen(tester, const ContactRequestScreen(requestId: 'r1'),
        overrides: [bridgeFacadeProvider.overrideWithValue(bridge)]);

    await tester.showKeyboard(find.byType(TextField));
    await send(tester, 'первый');
    expect(tester.testTextInput.hasAnyClients, isTrue);

    bridge.release(BridgeMethod.sendContactRequestText);
    await tester.pumpAndSettle();
    expect(find.text('первый'), findsOneWidget, reason: 'the sent bubble');
    expect(tester.testTextInput.hasAnyClients, isTrue);
  });
}
