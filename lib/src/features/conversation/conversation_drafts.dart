import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Unsent composer drafts, kept for the app's life so a draft outlives its
/// chat screen: a switch to another chat, or a mobile chat closed back to
/// the list. Nothing watches them, so this is a plain store, safe to use
/// from widget lifecycle methods.
final conversationDraftsProvider =
    Provider<ConversationDrafts>((ref) => ConversationDrafts());

class ConversationDrafts {
  final Map<String, TextEditingValue> _byKey = {};

  /// Removes and returns the draft of conversation [key], empty when none.
  TextEditingValue take(String key) =>
      _byKey.remove(key) ?? TextEditingValue.empty;

  /// Keeps [draft] for conversation [key]; an empty one clears it.
  void keep(String key, TextEditingValue draft) {
    if (draft.text.isEmpty) {
      _byKey.remove(key);
    } else {
      _byKey[key] = draft;
    }
  }

  /// Keeps [draft] for conversation [key] unless a newer one is waiting.
  void offer(String key, TextEditingValue draft) {
    if (!_byKey.containsKey(key)) keep(key, draft);
  }
}
