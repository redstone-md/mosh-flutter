import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/conversation_controller.dart';
import 'package:mosh/src/features/conversation/conversation_leave_prompt.dart';
import 'package:mosh/src/features/conversation/conversation_tools.dart'
    show isMobileBreakpoint;
import 'package:mosh/src/features/shared/confirm_dialog.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/state/active_conversation_key_provider.dart';
import 'package:mosh/src/state/conversation_providers.dart';

/// The ways out of a conversation: every kind can be left, and a personal
/// chat can also be blocked, which closes it too.
enum ConversationExit { leave, block }

/// Asks first, then leaves or blocks the conversation [target] and takes the
/// user away from it. [onLeft] runs once it is gone, before navigating. A
/// failure keeps the conversation on screen with the reason in its banner.
Future<void> exitConversation(
  BuildContext context,
  WidgetRef ref,
  AnyConversationTarget target,
  ConversationExit exit, {
  VoidCallback? onLeft,
}) async {
  final l = AppLocalizations.of(context)!;
  final snapshot = ref.read(conversationSnapshotProvider(target)).value;
  final prompt = switch (exit) {
    ConversationExit.leave => ConversationLeavePrompt.of(l, target, snapshot),
    ConversationExit.block => ConversationLeavePrompt.block(l, snapshot),
  };
  final confirmed = await showConfirmDialog(
    context: context,
    title: prompt.title,
    body: prompt.body,
    confirmLabel: prompt.confirmLabel,
    cancelLabel: l.dialogCancel,
    destructive: prompt.destructive,
  );
  if (!confirmed || !context.mounted) return;
  final controller = ref.read(conversationControllerProvider(target).notifier);
  final gone = await switch (exit) {
    ConversationExit.leave => controller.leave(),
    ConversationExit.block => controller.block(),
  };
  // A failed exit keeps the conversation on screen, so it stays the active
  // one until it has actually gone.
  if (!gone || !context.mounted) return;
  ref.read(activeConversationKeyProvider.notifier).clear();
  onLeft?.call();
  // On a wide window the chat route shows the "start a conversation" panel;
  // on a narrow one the rail is the way back.
  context.go(isMobileBreakpoint(context) ? AppRoutes.sessions : AppRoutes.chat);
}
