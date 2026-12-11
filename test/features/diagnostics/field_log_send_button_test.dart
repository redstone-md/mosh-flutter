// Nothing leaves for the developers until the user confirms what goes.
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/features/diagnostics/field_log_send_button.dart';
import 'package:mosh/src/features/diagnostics/field_log_upload.dart';

import '../../support/pump.dart';

void main() {
  Future<void> pumpButton(WidgetTester tester, FieldLogDelivery? deliver) =>
      pumpScreen(
        tester,
        const Scaffold(body: FieldLogSendButton()),
        overrides: [fieldLogDeliveryProvider.overrideWithValue(deliver)],
      );

  Future<void> tapSend(WidgetTester tester) async {
    await tester.tap(find.text('Send to developers'));
    await tester.pumpAndSettle();
  }

  testWidgets('cancelling the confirmation sends nothing', (tester) async {
    var sends = 0;
    await pumpButton(tester, () async {
      sends++;
      return true;
    });

    await tapSend(tester);
    expect(find.text('Send the log to the developers?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();

    expect(sends, 0);
    expect(find.text('Log sent.'), findsNothing);
  });

  testWidgets('confirming sends the log once and says so', (tester) async {
    var sends = 0;
    await pumpButton(tester, () async {
      sends++;
      return true;
    });

    await tapSend(tester);
    await tester.tap(find.text('Send'));
    await tester.pumpAndSettle();

    expect(sends, 1);
    expect(find.text('Log sent.'), findsOneWidget);
  });

  testWidgets('a send that fails says so', (tester) async {
    await pumpButton(tester, () async => throw const FieldLogUploadFailed());

    await tapSend(tester);
    await tester.tap(find.text('Send'));
    await tester.pumpAndSettle();

    expect(find.text('Could not send the log.'), findsOneWidget);
  });

  testWidgets('an empty log says so', (tester) async {
    await pumpButton(tester, () async => false);

    await tapSend(tester);
    await tester.tap(find.text('Send'));
    await tester.pumpAndSettle();

    expect(find.text('The log is empty so far.'), findsOneWidget);
  });

  testWidgets('a build that cannot send offers nothing', (tester) async {
    await pumpButton(tester, null);

    expect(find.text('Send to developers'), findsNothing);
  });
}
