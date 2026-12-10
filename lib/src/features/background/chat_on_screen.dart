import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/features/lock/android_app_access.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/state/active_conversation_key_provider.dart';

import 'android_waiting_owner.dart';

/// Tells Android's background delivery which chat the user is reading, so
/// its messages raise no notification while every other chat's do, and
/// clears what was posted for a chat once the user opens it, as Telegram
/// and Signal do. No chat counts while Mosh is off screen or the app lock
/// covers it.
final chatOnScreenProvider = Provider<void>((ref) {
  final waiting = ref.watch(androidWaitingOwnerProvider);
  if (waiting == null) return;
  final platform = waiting.platform;
  final access = ref.watch(androidAppAccessProvider);
  String? reading() =>
      platform.state?.interactive == true && access?.chatsInteractive != false
          ? ref.read(activeConversationKeyProvider)
          : null;
  String? cleared;
  void changed() {
    final chat = reading();
    if (chat == cleared) return;
    cleared = chat;
    if (chat != null) platform.clearChatNotifications(chat).ignore();
  }

  waiting.delivery.onScreen =
      (target) => reading() == ConversationRef.ofBridge(target).key;
  ref.listen(activeConversationKeyProvider, (_, __) => changed());
  platform.addListener(changed);
  access?.addListener(changed);
  ref.onDispose(() {
    waiting.delivery.onScreen = null;
    platform.removeListener(changed);
    access?.removeListener(changed);
  });
  changed();
});
