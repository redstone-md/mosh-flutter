import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/conversation/conversation_message_row.dart';
import 'package:mosh/src/features/shared/media_viewer.dart';
import 'package:mosh/src/gateway/conversation_target.dart' show DmTarget;
import 'package:mosh/src/rust/attachment_runtime.dart';
import 'package:mosh/src/rust/conversation/attachments.dart';

import '../../support/conversation_cases.dart';
import '../../support/scriptable_gateway.dart';

Finder _rowIcon(bool own, IconData icon) => find.descendant(
      of: find.byWidgetPredicate((widget) =>
          widget is ConversationMessageRow && widget.message.own == own),
      matching: find.byIcon(icon),
    );

AttachmentDescriptor _voice() => AttachmentDescriptor(
    attachmentId: 'voice',
    contentHash: 'voice-hash',
    fileName: 'voice.m4a',
    mime: 'audio/mp4',
    totalSize: BigInt.from(1024),
    voice: const VoiceMeta(durationMs: 4200, peaksB64: ''));

// The decisions behind these rows (direction, state, what a press does) are
// tested on ConversationAttachment and attachmentAction; these tests keep the
// rows' wiring, once per kind where the kind's snapshot feeds the row.
void main() {
  final dm = conversationCases().first;

  testWidgets('each row retains its ownership for the same attachment id',
      (tester) async {
    final gateway = ScriptableGateway();
    final file = testAttachment(attachmentId: 'shared-id', mime: 'image/png');
    await pumpConversation(tester, dm, gateway: gateway, messages: [
      TestMessage.own(messageId: 'own', attachment: file),
      TestMessage(messageId: 'incoming', attachment: file),
    ]);

    await tester.tap(_rowIcon(true, MoshIcons.file));
    await tester.pump();
    expect(gateway.countOf(GatewayMethod.downloadAttachment), 0);
    expect(find.byType(MediaViewer), findsNothing);

    expect(tester.takeException(), isNull);

    await tester.tap(_rowIcon(false, MoshIcons.download));
    await tester.pump();
    expect(gateway.countOf(GatewayMethod.downloadAttachment), 1);
    expect(find.byType(MediaViewer), findsNothing);
    expect(tester.takeException(), isNull);
  });

  for (final own in [true, false]) {
    testWidgets('own=$own voice uses message ownership without transfer state',
        (tester) async {
      final gateway = ScriptableGateway();
      final voice = _voice();
      await pumpConversation(tester, dm, gateway: gateway, messages: [
        own
            ? TestMessage.own(attachment: voice)
            : TestMessage(attachment: voice),
      ]);

      await tester.tap(_rowIcon(own, MoshIcons.play));
      await tester.pump();

      expect(gateway.countOf(GatewayMethod.downloadAttachment), own ? 0 : 1);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('incoming transfers keep their cancel action', (tester) async {
    final gateway = ScriptableGateway();
    final file = testAttachment(attachmentId: 'incoming-download');
    await pumpConversation(tester, dm, gateway: gateway, messages: [
      TestMessage(attachment: file),
    ], attachments: [
      testAttachmentView(
          attachmentId: file.attachmentId,
          state: AttachmentState.downloading,
          completedChunks: 1,
          chunkCount: 2),
    ]);

    await tester.tap(_rowIcon(false, MoshIcons.close));
    await tester.pump();

    expect(gateway.countOf(GatewayMethod.cancelAttachment), 1);
    expect(gateway.countOf(GatewayMethod.downloadAttachment), 0);
    expect(tester.takeException(), isNull);
  });

  // The bar names the sender each kind maps, and the year only for a file of
  // another year; the year is shared, so it runs on the DM alone.
  final thisYear = DateTime.now().year;
  for (final testCase in conversationCases()) {
    for (final (year, date) in [
      (thisYear, 'Nov 21'),
      if (testCase.target is DmTarget)
        (thisYear - 1, 'Nov 21, ${thisYear - 1}'),
    ]) {
      testWidgets(
          '${testCase.label}: a downloaded video opens in the viewer under its sender and time ($date)',
          (tester) async {
        final file = testAttachment(attachmentId: 'clip', mime: 'video/mp4');
        final sentAt = DateTime(year, 11, 21, 9, 38);
        await pumpConversation(tester, testCase, messages: [
          TestMessage(
              fromDevice: 'Maya Chen',
              sentAtMs: BigInt.from(sentAt.millisecondsSinceEpoch),
              attachment: file),
        ], attachments: [
          testAttachmentView(
              attachmentId: 'clip',
              state: AttachmentState.available,
              localPath: '/downloads/clip.mp4'),
        ]);

        await tester.tap(_rowIcon(false, MoshIcons.file));
        await tester.pumpAndSettle();

        expect(
            find.descendant(
                of: find.byType(MediaViewer),
                matching: find.text('Maya Chen, $date at 9:38 AM')),
            findsOneWidget);
        // A file that is here can be saved from the bar.
        expect(
            tester
                .widget<IconButton>(
                    find.widgetWithIcon(IconButton, MoshIcons.download))
                .onPressed,
            isNotNull);
      });
    }
  }
}
