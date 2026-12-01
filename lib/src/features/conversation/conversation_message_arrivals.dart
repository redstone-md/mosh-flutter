import 'package:mosh/src/features/conversation/conversation_snapshot.dart';

/// Which messages of a feed arrived while it was open, so they animate in.
/// Messages already there when the feed opened, or when it switched to
/// another chat, never do; nor does one the user sent.
class MessageArrivals {
  final _seen = <String>{};
  final _arrived = <String>{};

  /// Starts over with [messages] as already shown.
  void reset(List<ConversationMessage> messages) {
    _seen.clear();
    _arrived.clear();
    _seen.addAll(messages.map(messageKey));
  }

  /// Takes the feed's next [messages]: the incoming ones not seen before
  /// have arrived, and the earlier arrivals are no longer new.
  void update(List<ConversationMessage> messages) {
    _arrived.clear();
    for (final m in messages) {
      final key = messageKey(m);
      if (_seen.add(key) && !m.own) _arrived.add(key);
    }
  }

  /// Whether the message under [key] has just arrived.
  bool arrived(String key) => _arrived.contains(key);
}

/// Names a message across rebuilds: its id, or, before it has one, what it
/// says and who sent it when, told apart by its instance.
String messageKey(ConversationMessage m) =>
    m.messageId ??
    '${m.fromDevice}:${m.sentAtMs}:${m.body}:${identityHashCode(m)}';
