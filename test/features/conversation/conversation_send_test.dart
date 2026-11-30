// Sending text and files from a conversation share one test process;
// each case library keeps its own fixtures and setup.
import 'package:flutter_test/flutter_test.dart';

import 'conversation_send_cases.dart' as conversation_send;
import 'conversation_keyboard_send_cases.dart' as conversation_keyboard_send;
import 'conversation_attachment_cases.dart' as conversation_attachment;

void main() {
  group('conversation_send', conversation_send.main);
  group('conversation_keyboard_send', conversation_keyboard_send.main);
  group('conversation_attachment', conversation_attachment.main);
}
