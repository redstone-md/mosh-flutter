// The "My address" card on the private chat screen (ADR 0056): Copy, the
// QR and Reset with its confirmation.
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/device_link/device_link_qr.dart';
import 'package:mosh/src/features/onboarding/chat_create_step.dart';
import 'package:mosh/src/rust/api/contact_address.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import '../../support/message_selection.dart' show captureClipboard;
import '../../support/pump.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';

const _link = 'mosh://contact/AQBhbmlh';
const _resetLink = 'mosh://contact/AQBuZXc';

void main() {
  late ScriptableGateway gateway;
  late ScriptableBridge bridge;

  setUp(() {
    gateway = ScriptableGateway();
    bridge = ScriptableBridge(conversations: gateway.conversations)
      ..contactLink = _link
      ..resetContactLink = _resetLink;
  });

  Future<AppLocalizations> pumpCreateStep(WidgetTester tester) async {
    await pumpScreen(tester, Scaffold(body: ChatCreateStep(onOpened: (_) {})),
        overrides: [
          bridgeFacadeProvider.overrideWithValue(bridge),
          gatewayProvider.overrideWithValue(gateway),
        ]);
    return AppLocalizations.of(tester.element(find.byType(ChatCreateStep)))!;
  }

  Finder button(String label) => find.widgetWithText(OutlinedButton, label);

  // Only the QR carries the one-time secret of an in-person meeting
  // (MOSH-175); a copied link is shared and makes nobody trusted.
  testWidgets('Copy gives the link and the QR adds a one-time secret',
      (tester) async {
    final copied = captureClipboard(tester);
    final l = await pumpCreateStep(tester);

    await tester.tap(button(l.contactAddressCopy));
    await tester.pumpAndSettle();
    expect(copied, [_link]);
    expect(
        find.widgetWithText(OutlinedButton, l.onboardCopied), findsOneWidget);

    await tester.tap(button(l.contactAddressQr));
    await tester.pumpAndSettle();
    expect(find.text(l.contactAddressQrTitle), findsOneWidget);
    expect(tester.widget<DeviceLinkQr>(find.byType(DeviceLinkQr)).uri,
        '$_link#met=AAAA');
  });

  testWidgets('Reset happens only after confirmation', (tester) async {
    final l = await pumpCreateStep(tester);

    await tester.tap(button(l.contactAddressReset));
    await tester.pumpAndSettle();
    expect(find.text(l.contactAddressResetTitle), findsOneWidget);
    await tester.tap(find.widgetWithText(TextButton, l.dialogCancel));
    await tester.pumpAndSettle();
    expect(bridge.countOf(BridgeMethod.resetContactAddress), 0);
    expect(find.text(_link), findsOneWidget);

    await tester.tap(button(l.contactAddressReset));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, l.contactAddressReset));
    await tester.pumpAndSettle();
    expect(bridge.countOf(BridgeMethod.resetContactAddress), 1);
    expect(find.text(_resetLink), findsOneWidget);
    expect(find.text(_link), findsNothing);

    await tester.tap(button(l.contactAddressQr));
    await tester.pumpAndSettle();
    expect(tester.widget<DeviceLinkQr>(find.byType(DeviceLinkQr)).uri,
        startsWith(_resetLink));
  });

  testWidgets(
      'a linked device that still fetches the address shows it once fetched',
      (tester) async {
    bridge.failNext(BridgeMethod.ensureContactAddress,
        error: const ContactAddressFailure(
            kind: ContactAddressErrorKind.syncing, message: 'syncing'),
        times: 2);
    final l = await pumpCreateStep(tester);
    expect(find.text(_link), findsNothing);
    expect(find.text(l.contactErrorSyncing), findsNothing);

    await tester.pump(const Duration(seconds: 2));
    await tester.pump(const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect(find.text(_link), findsOneWidget);
    expect(bridge.countOf(BridgeMethod.ensureContactAddress), 3);
  });

  testWidgets('an unavailable address is said once, not retried',
      (tester) async {
    bridge.failAlways(BridgeMethod.ensureContactAddress,
        error: const ContactAddressFailure(
            kind: ContactAddressErrorKind.unavailable, message: 'unavailable'));
    final l = await pumpCreateStep(tester);
    await tester.pump(const Duration(seconds: 5));
    expect(find.text(l.contactErrorUnavailable), findsOneWidget);
    expect(bridge.countOf(BridgeMethod.ensureContactAddress), 1);
  });

  testWidgets('a failed reset keeps the shown link and says why',
      (tester) async {
    bridge.failAlways(BridgeMethod.resetContactAddress,
        error: const ContactAddressFailure(
            kind: ContactAddressErrorKind.unavailable, message: 'unavailable'));
    final l = await pumpCreateStep(tester);

    await tester.tap(button(l.contactAddressReset));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, l.contactAddressReset));
    await tester.pumpAndSettle();

    expect(find.text(_link), findsOneWidget);
    expect(find.text(l.contactErrorUnavailable), findsOneWidget);
  });
}
