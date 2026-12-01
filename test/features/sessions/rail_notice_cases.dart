import 'package:flutter/widgets.dart' show Locale;
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/sessions/rail_notice.dart';

final _l = lookupAppLocalizations(const Locale('en'));

void main() {
  group('railListNotice', () {
    test('no chats and nothing else', () {
      expect(
          railListNotice(_l,
              compact: false,
              otherContent: false,
              chats: 0,
              shown: 0,
              query: ''),
          (
            title: 'No conversations yet',
            detail: 'Start one, or open an invite link someone sent you',
          ));
    });

    test('no chats beside an invitation, a status or an organization', () {
      expect(
          railListNotice(_l,
              compact: false,
              otherContent: true,
              chats: 0,
              shown: 0,
              query: ''),
          isNull);
    });

    test('no chats in the collapsed strip', () {
      expect(
          railListNotice(_l,
              compact: true,
              otherContent: false,
              chats: 0,
              shown: 0,
              query: ''),
          isNull);
    });

    test('one of three chats shown', () {
      expect(
          railListNotice(_l,
              compact: false,
              otherContent: false,
              chats: 3,
              shown: 1,
              query: 'ali'),
          isNull);
    });

    test('no chat of the chosen kind', () {
      expect(
          railListNotice(_l,
              compact: false,
              otherContent: false,
              chats: 3,
              shown: 0,
              query: ''),
          (title: 'No matching chats', detail: null));
    });

    test('a search of only spaces that hides every chat', () {
      expect(
          railListNotice(_l,
              compact: false,
              otherContent: false,
              chats: 3,
              shown: 0,
              query: '   '),
          (title: 'No matching chats', detail: null));
    });

    test('a search with spaces around it that matches nothing', () {
      expect(
          railListNotice(_l,
              compact: false,
              otherContent: true,
              chats: 3,
              shown: 0,
              query: ' Bob '),
          (
            title: 'Nothing matches “Bob”',
            detail: 'Search looks through chat names and messages',
          ));
    });

    test('a search that matches nothing in the collapsed strip', () {
      expect(
          railListNotice(_l,
              compact: true,
              otherContent: false,
              chats: 3,
              shown: 0,
              query: 'Bob'),
          isNull);
    });
  });
}
