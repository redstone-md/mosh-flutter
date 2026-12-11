import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/background/android_waiting_owner.dart';
import 'package:mosh/src/features/background/background_commands.dart';
import 'package:mosh/src/features/background/chat_on_screen.dart';
import 'package:mosh/src/features/lock/android_app_access.dart';
import 'package:mosh/src/platform/android_waiting_platform.dart';
import 'package:mosh/src/rust/api/conversation.dart';
import 'package:mosh/src/state/active_conversation_key_provider.dart';

const _open =
    BridgeConversationRef(kind: BridgeConversationKind.dm, id: 'open');
const _other =
    BridgeConversationRef(kind: BridgeConversationKind.dm, id: 'other');

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  late List<String> cleared;
  setUp(() => cleared = []);

  /// The pump's rule with Mosh on screen or not, behind `access` when the
  /// app lock exists, and the chat `open` being read.
  Future<bool Function(BridgeConversationRef)> rule(
      {required bool interactive, AndroidAppAccess? access}) async {
    binding.defaultBinaryMessenger
        .setMockMethodCallHandler(AndroidWaitingPlatform.channel, (call) async {
      if (call.method == 'clearChatNotifications') {
        cleared.add(call.arguments as String);
        return null;
      }
      return {
        'revision': 1,
        'intentRevision': 1,
        'interactive': interactive,
        'waitingEnabled': true,
        'serviceRunning': true,
        'setupComplete': true,
        'notificationsAllowed': true,
        'batteryExempt': true,
      };
    });
    final platform = AndroidWaitingPlatform();
    final owner = AndroidWaitingOwner(platform, BackgroundCommands());
    final container = ProviderContainer(overrides: [
      androidWaitingOwnerProvider.overrideWithValue(owner),
      androidAppAccessProvider.overrideWithValue(access),
    ]);
    addTearDown(() {
      container.dispose();
      owner.dispose();
      platform.dispose();
      access?.dispose();
      binding.defaultBinaryMessenger
          .setMockMethodCallHandler(AndroidWaitingPlatform.channel, null);
    });
    await platform.refresh();
    container.listen(chatOnScreenProvider, (_, __) {});
    container.read(activeConversationKeyProvider.notifier).set('dm:open');
    return owner.delivery.onScreen!;
  }

  test('the chat being read is on screen and no other chat is', () async {
    final onScreen = await rule(interactive: true);

    expect(onScreen(_open), isTrue);
    expect(onScreen(_other), isFalse);
  });

  // As in Telegram and Signal: what was posted for a chat is read once the
  // user opens it, and only then.
  test('opening a chat clears its notifications once', () async {
    await rule(interactive: true);
    await pumpEventQueue();
    expect(cleared, ['dm:open']);

    await rule(interactive: false);
    await pumpEventQueue();
    expect(cleared, ['dm:open'], reason: 'a chat off screen is not read');
  });

  test('no chat is on screen behind the app lock or in the background',
      () async {
    // An access owner that has not been let in covers the chats.
    final locked = await rule(interactive: true, access: AndroidAppAccess());
    expect(locked(_open), isFalse);

    final away = await rule(interactive: false);
    expect(away(_open), isFalse);
    await pumpEventQueue();
    expect(cleared, isEmpty);
  });
}
