import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import 'package:mosh/src/features/contact/contact_request_composer.dart';
import 'package:mosh/src/features/contact/contact_request_panel.dart';
import 'package:mosh/src/features/conversation/conversation_tools.dart'
    show isMobileBreakpoint;
import 'package:mosh/src/features/shared/avatar.dart';
import 'package:mosh/src/features/shared/rail_back_button.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/rust/contact_address/snapshot.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';

/// A message request before Accept (ADR 0056). The owner reads the texts
/// and decides; the opener sees whether the request arrived and may keep
/// writing. Once the chat exists the request is gone and the screen opens
/// the chat. A request deleted or blocked here gives way to the chat list.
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

  void _left(ContactRequestSnapshot before) {
    if (before.chatSessionId case final chat? when !_decided) {
      context.go(AppRoutes.dmFor(chat));
    } else if (isMobileBreakpoint(context)) {
      backToRail(context);
    } else {
      context.go(AppRoutes.chat);
    }
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(contactRequestProvider(widget.requestId), (before, next) {
      if (before != null && next == null) _left(before);
    });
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
              for (final message in request.messages) _Bubble(message),
            ],
          ),
        ),
        Padding(
          padding: const EdgeInsets.all(16),
          child: request.incoming
              ? ContactRequestPanel(
                  request: request, onDecided: () => _decided = true)
              : ContactRequestComposer(
                  request: request, onDecided: () => _decided = true),
        ),
      ]),
    );
  }
}

class _Bubble extends StatelessWidget {
  const _Bubble(this.message);

  final ContactRequestMessage message;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Align(
      alignment: message.own ? Alignment.centerRight : Alignment.centerLeft,
      child: Container(
        margin: const EdgeInsets.symmetric(vertical: 4),
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
        decoration: BoxDecoration(
          color: message.own
              ? scheme.primaryContainer
              : scheme.surfaceContainerHigh,
          borderRadius: BorderRadius.circular(12),
        ),
        child: Text(message.body),
      ),
    );
  }
}
