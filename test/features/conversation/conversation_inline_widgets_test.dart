import 'package:flutter_test/flutter_test.dart';

import 'unread_badge_cases.dart' as unread_badge;
import 'typing_hint_cases.dart' as typing_hint;
import 'conversation_search_box_cases.dart' as conversation_search_box;
import 'mobile_conversation_search_cases.dart' as mobile_conversation_search;
import 'peer_nickname_cases.dart' as peer_nickname;
import 'conversation_composer_cases.dart' as conversation_composer;
import 'chat_rename_cases.dart' as chat_rename;

void main() {
  group('unread_badge', unread_badge.main);
  group('typing_hint', typing_hint.main);
  group('conversation_search_box', conversation_search_box.main);
  group('mobile_conversation_search', mobile_conversation_search.main);
  group('peer_nickname', peer_nickname.main);
  group('conversation_composer', conversation_composer.main);
  group('chat_rename', chat_rename.main);
}
