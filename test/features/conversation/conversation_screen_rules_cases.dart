// What the conversation screen decides from the window and the app's
// state: where the details go, and whether the user is looking at the chat.
import 'package:flutter/widgets.dart' show AppLifecycleState;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/conversation_screen_rules.dart';

void main() {
  group('detailsDockedAt', () {
    test('1279 wide', () {
      expect(detailsDockedAt(1279), isFalse);
    });

    test('1280 wide', () {
      expect(detailsDockedAt(1280), isTrue);
    });
  });

  group('conversationIsViewed', () {
    test('on screen in a resumed app', () {
      expect(
          conversationIsViewed(
              onScreen: true,
              lifecycle: AppLifecycleState.resumed,
              chatsInteractive: null),
          isTrue);
    });

    test('before the platform reports a lifecycle', () {
      expect(
          conversationIsViewed(
              onScreen: true, lifecycle: null, chatsInteractive: null),
          isTrue);
    });

    test('kept offstage behind the chat list', () {
      expect(
          conversationIsViewed(
              onScreen: false,
              lifecycle: AppLifecycleState.resumed,
              chatsInteractive: null),
          isFalse);
    });

    test('in an unfocused window', () {
      expect(
          conversationIsViewed(
              onScreen: true,
              lifecycle: AppLifecycleState.inactive,
              chatsInteractive: null),
          isFalse);
    });

    test('in a hidden app', () {
      expect(
          conversationIsViewed(
              onScreen: true,
              lifecycle: AppLifecycleState.hidden,
              chatsInteractive: null),
          isFalse);
    });

    test('in a paused app', () {
      expect(
          conversationIsViewed(
              onScreen: true,
              lifecycle: AppLifecycleState.paused,
              chatsInteractive: null),
          isFalse);
    });

    test('Android app access unlocked', () {
      expect(
          conversationIsViewed(
              onScreen: true,
              lifecycle: AppLifecycleState.resumed,
              chatsInteractive: true),
          isTrue);
    });

    test('Android app access locked', () {
      expect(
          conversationIsViewed(
              onScreen: true,
              lifecycle: AppLifecycleState.resumed,
              chatsInteractive: false),
          isFalse);
    });
  });
}
