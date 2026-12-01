import 'package:flutter/widgets.dart' show AppLifecycleState;

/// The narrowest window that docks a conversation's details beside it.
/// Narrower windows open the details as a drawer.
const double kDetailsDockWidth = 1280;

/// Whether a window [width] wide docks the conversation's details beside
/// the chat.
bool detailsDockedAt(double width) => width >= kDetailsDockWidth;

/// Whether the user is looking at a conversation, so viewing it may mark
/// its messages read. The chat must be [onScreen], the app resumed (a
/// [lifecycle] the platform has not reported yet counts as resumed) and
/// chats not locked by Android app access ([chatsInteractive] is null off
/// Android). An unfocused window still shows the chat, but its new messages
/// stay unread and toast.
bool conversationIsViewed({
  required bool onScreen,
  required AppLifecycleState? lifecycle,
  required bool? chatsInteractive,
}) =>
    onScreen &&
    (lifecycle == null || lifecycle == AppLifecycleState.resumed) &&
    chatsInteractive != false;
