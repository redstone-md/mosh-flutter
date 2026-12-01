import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/shared/attachment_picker.dart';

import '../../support/conversation_cases.dart';

// The composer and its error report are the shared screen's, so this runs
// on the DM.
void main() {
  testWidgets('a late preview error survives closing the chat', (tester) async {
    await pumpConversation(tester, conversationCases().first);
    final report =
        tester.widget<AttachmentPicker>(find.byType(AttachmentPicker)).onError;
    await tester.pumpWidget(const SizedBox());
    report(AttachmentPickError.previewUnavailable);
    expect(tester.takeException(), isNull);
  });
}
