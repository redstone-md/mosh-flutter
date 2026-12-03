import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/features/contact/contact_request_composer.dart';
import 'package:mosh/src/features/contact/contact_request_panel.dart';
import 'package:mosh/src/features/conversation/conversation_helpers.dart'
    show messageBodyStyle;
import 'package:mosh/src/features/conversation/conversation_tools.dart'
    show isMobileBreakpoint;
import 'package:mosh/src/features/conversation/message_bubble.dart';
import 'package:mosh/src/features/conversation/message_tone.dart';
import 'package:mosh/src/features/shared/avatar.dart';
import 'package:mosh/src/features/shared/rail_back_button.dart';
import 'package:mosh/src/gateway/conversation_target.dart'
    show ConversationKind;
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/rust/contact_address/snapshot.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';
import 'package:mosh/src/state/conversation_providers.dart';

/// A message request before Accept (ADR 0056). The owner reads the texts
/// and decides; the opener sees whether the request arrived and may keep
/// writing. Once the chat exists the screen opens it: the owner's request is
/// gone by then, and the opener's is dismissed after the chat opens. A
/// request deleted, blocked or withdrawn here, or withdrawn by its opener,
/// gives way to the chat list.
class ContactRequestScreen extends ConsumerStatefulWidget {
  const ContactRequestScreen({super.key, required this.requestId});

  final String requestId;

  @override
  ConsumerState<ContactRequestScreen> createState() =>
      _ContactRequestScreenState();
}

class _ContactRequestScreenState extends ConsumerState<ContactRequestScreen> {
  /// Set by Delete, Block and a withdrawal: the request goes without
  /// becoming a chat.
  bool _decided = false;
  bool _joining = false;

  @override
  void initState() {
    super.initState();
    ref.listenManual<ContactRequestSnapshot?>(
        contactRequestProvider(widget.requestId), _changed,
        fireImmediately: true);
  }

  void _changed(ContactRequestSnapshot? before, ContactRequestSnapshot? next) {
    if (next?.joinedChat case final chat?) {
      _openJoined(chat);
    } else if (before != null && next == null && !_joining) {
      _left(before);
    }
  }

  /// Opens the chat a sent request became, after the frame that showed it,
  /// and dismisses the request. A dismissal that fails leaves the request,
  /// which leads to the same chat when it is opened again.
  void _openJoined(String chat) {
    if (_joining) return;
    _joining = true;
    final requests = ref.read(contactRequestsProvider.notifier);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      context.go(AppRoutes.dmFor(chat));
      requests.dismissJoined(widget.requestId).ignore();
    });
  }

  /// Opens the chat an accepted request became, once the chat list holds
  /// it. A linked device may have admitted the opener with its own
  /// invitation instead, which reaches this one later, so without the
  /// chat the screen gives way to the list.
  Future<void> _left(ContactRequestSnapshot before) async {
    final chat = before.chatSessionId;
    final opens = chat != null && !_decided && await _listed(chat);
    if (!mounted) return;
    if (opens) {
      context.go(AppRoutes.dmFor(chat));
    } else if (isMobileBreakpoint(context)) {
      backToRail(context);
    } else {
      context.go(AppRoutes.chat);
    }
  }

  /// Whether the DM list, read afresh, holds [chat].
  Future<bool> _listed(String chat) async {
    final chats = conversationListProvider(ConversationKind.dm);
    await ref.read(chats.notifier).refresh();
    if (!mounted) return false;
    return switch (ref.read(chats).value) {
      DmConversationList(:final snapshot) =>
        snapshot.sessions.any((session) => session.sessionId == chat),
      _ => false,
    };
  }

  @override
  Widget build(BuildContext context) {
    final request = ref.watch(contactRequestProvider(widget.requestId));
    if (request == null) return const Scaffold();
    return Scaffold(
      appBar: AppBar(
        leading: railBackButton(context),
        title: Row(children: [
          Avatar(name: request.name, radius: 16),
          const SizedBox(width: 12),
          Flexible(child: Text(request.name, overflow: TextOverflow.ellipsis)),
        ]),
      ),
      body: Column(children: [
        Expanded(
          child: ListView(
            padding: const EdgeInsets.all(16),
            children: [
              for (final (index, message) in request.messages.indexed)
                _Bubble(message,
                    grouped: index > 0 &&
                        request.messages[index - 1].own == message.own,
                    continuesBelow: index + 1 < request.messages.length &&
                        request.messages[index + 1].own == message.own),
            ],
          ),
        ),
        Padding(
          padding: const EdgeInsets.all(16),
          child: request.incoming
              ? ContactRequestPanel(
                  request: request, onDecided: (decided) => _decided = decided)
              : ContactRequestComposer(
                  request: request, onDecided: (decided) => _decided = decided),
        ),
      ]),
    );
  }
}

/// A text of the request in the chat's own bubble: the user's on the
/// outgoing fill with its ink, the other side's on a surface.
class _Bubble extends StatelessWidget {
  const _Bubble(this.message,
      {required this.grouped, required this.continuesBelow});

  final ContactRequestMessage message;
  final bool grouped, continuesBelow;

  @override
  Widget build(BuildContext context) {
    final tone = MessageTone.of(context, own: message.own);
    return Align(
      alignment: message.own
          ? AlignmentDirectional.centerEnd
          : AlignmentDirectional.centerStart,
      child: Padding(
        padding: EdgeInsets.only(top: grouped ? 2 : MoshSpace.s2),
        child: MessageBubble(
          id: message.messageId,
          tone: tone,
          grouped: grouped,
          continuesBelow: continuesBelow,
          child: Text(message.body, style: messageBodyStyle(context, tone)),
        ),
      ),
    );
  }
}
