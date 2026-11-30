import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/conversation/attachment_card.dart';
import 'package:mosh/src/rust/conversation/attachments.dart';
import 'package:mosh/src/rust/outbound_delivery.dart';

import '../../support/conversation_cases.dart';
import '../../support/message_selection.dart';
import '../../support/scriptable_gateway.dart';

final _controls = [
  (
    'download',
    find.descendant(
        of: find.byType(AttachmentCard),
        matching: find.byIcon(MoshIcons.download)),
    GatewayMethod.downloadAttachment,
    TestMessage(
        messageId: 'file', attachment: testAttachment(attachmentId: 'file')),
    <AttachmentView>[],
  ),
  (
    'cancel download',
    find.descendant(
        of: find.byType(AttachmentCard),
        matching: find.byIcon(MoshIcons.close)),
    GatewayMethod.cancelAttachment,
    TestMessage(
        messageId: 'file', attachment: testAttachment(attachmentId: 'file')),
    [
      testAttachmentView(
          attachmentId: 'file',
          state: AttachmentState.downloading,
          chunkCount: 10,
          completedChunks: 2),
    ],
  ),
  (
    'retry',
    find.text('Retry'),
    GatewayMethod.retry,
    const TestMessage.own(
        body: 'failed text',
        messageId: 'failed',
        deliveryStatus: MessageDeliveryStatus.failed,
        retryable: true),
    <AttachmentView>[],
  ),
];

// The row controls sit in the same row for every kind, so they run on the DM.
void main() {
  final dm = conversationCases().first;
  for (final (label, control, method, message, attachments) in _controls) {
    testWidgets('selection blocks keyboard $label and restores it on Cancel',
        (tester) async {
      final gateway = ScriptableGateway();
      await pumpConversation(tester, dm,
          gateway: gateway,
          messages: [
            message,
            const TestMessage(body: 'pick this', messageId: 'pick'),
          ],
          attachments: attachments);
      final focus = Focus.of(tester.element(control));
      focus.requestFocus();
      await tester.pump();
      expect(focus.hasPrimaryFocus, isTrue);
      await startMessageSelection(tester, 'pick this');
      focus.requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(gateway.countOf(method), 0);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(Focus.of(tester.element(control)), same(focus));
      focus.requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(gateway.countOf(method), 1);
    }, variant: TargetPlatformVariant.only(TargetPlatform.windows));
  }

  testWidgets('selection turns a click on a row control into a pick',
      (tester) async {
    final (_, control, method, message, attachments) = _controls.first;
    final gateway = ScriptableGateway();
    await pumpConversation(tester, dm,
        gateway: gateway,
        messages: [
          message,
          const TestMessage(body: 'pick this', messageId: 'pick'),
        ],
        attachments: attachments);
    await startMessageSelection(tester, 'pick this');

    // The row takes the click, so the control itself is never hit.
    await tester.tap(control, warnIfMissed: false);
    await tester.pumpAndSettle();

    expect(gateway.countOf(method), 0);
    expect(find.text('Selected: 2'), findsOneWidget);
  }, variant: TargetPlatformVariant.only(TargetPlatform.windows));
}
