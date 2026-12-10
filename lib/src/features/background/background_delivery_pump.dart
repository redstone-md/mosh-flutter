import 'package:mosh/src/platform/android_waiting_platform.dart';
import 'package:mosh/src/rust/api/conversation.dart';
import 'package:mosh/src/rust/persistence/background_delivery.dart';
import 'background_commands.dart';
import 'android_background_calls.dart';

/// Replays durable revisions with the same OS identity; refusal is never acked.
class BackgroundDeliveryPump {
  BackgroundDeliveryPump(this.commands, this.platform, this.calls);
  final BackgroundCommands commands;
  final AndroidWaitingPlatform platform;
  final AndroidBackgroundCalls calls;

  /// Whether the user is looking at `target`'s chat right now: its message
  /// needs no alert, as in Telegram and Signal. Null before the app wires
  /// it, when nothing is on screen.
  bool Function(BridgeConversationRef target)? onScreen;

  /// Bounded batches yield to foreground work. True requests another turn.
  Future<bool> flush() async {
    for (var batch = 0; batch < 4; batch++) {
      final entries = await commands.pending();
      var refused = false;
      for (final entry in entries) {
        final posted = await _publish(entry);
        if (posted) {
          await commands.acknowledge(entry);
        } else {
          refused = true;
        }
      }
      if (refused || entries.length < 16) return false;
      await Future<void>.delayed(Duration.zero);
    }
    return true;
  }

  Future<bool> _publish(BackgroundNotification entry) async {
    if (entry.call != null) return calls.publish(entry);
    // Taken as shown: the chat on screen has it already.
    if (!entry.request && onScreen?.call(entry.target) == true) return true;
    final shown = entry.request
        ? platform.publishRequestNotification(
            id: entry.id, revision: entry.revision.toInt())
        : platform.publishNotification(
            id: entry.id,
            revision: entry.revision.toInt(),
            messageCount: entry.messageCount,
            chat: chatKey(entry.target),
            sender: entry.sender,
            text: entry.text,
          );
    return await shown == 'posted';
  }
}

/// How the app names `target`'s conversation (`ConversationRef.key`); the
/// bridge and the app spell the kinds alike.
String chatKey(BridgeConversationRef target) =>
    '${target.kind.name}:${target.id}';
