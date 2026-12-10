import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/features/lock/android_app_access.dart';
import 'package:mosh/src/state/active_conversation_key_provider.dart';

import 'android_waiting_owner.dart';

/// Tells Android's background delivery which chat the user is reading, so
/// its messages raise no notification while every other chat's do. No chat
/// counts while Mosh is off screen or the app lock covers it.
final chatOnScreenProvider = Provider<void>((ref) {
  final waiting = ref.watch(androidWaitingOwnerProvider);
  if (waiting == null) return;
  waiting.delivery.onScreen = (target) =>
      waiting.platform.state?.interactive == true &&
      ref.read(androidAppAccessProvider)?.chatsInteractive != false &&
      ref.read(activeConversationKeyProvider) ==
          '${target.kind.name}:${target.id}';
  ref.onDispose(() => waiting.delivery.onScreen = null);
});
