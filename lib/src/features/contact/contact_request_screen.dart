import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/contact/contact_request_panel.dart';
import 'package:mosh/src/features/conversation/conversation_tools.dart'
    show isMobileBreakpoint;
import 'package:mosh/src/features/shared/avatar.dart';
import 'package:mosh/src/features/shared/conversation_action_error.dart';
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
  /// Set by Delete and Block: the request goes without becoming a chat.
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
              : _RequestComposer(request: request),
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

/// The opener's side: where the request stands, and more texts.
class _RequestComposer extends ConsumerStatefulWidget {
  const _RequestComposer({required this.request});

  final ContactRequestSnapshot request;

  @override
  ConsumerState<_RequestComposer> createState() => _RequestComposerState();
}

class _RequestComposerState extends ConsumerState<_RequestComposer> {
  final _text = TextEditingController();
  ConversationActionError? _error;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    final body = _text.text.trim();
    if (body.isEmpty) return;
    _text.clear();
    setState(() => _error = null);
    try {
      await ref
          .read(contactRequestsProvider.notifier)
          .write(widget.request.requestId, body);
    } catch (error) {
      if (!mounted) return;
      _text.text = body;
      setState(() => _error = ConversationActionError.of(error));
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final delivered = widget.request.status == ContactRequestStatus.delivered;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Text(
        _error?.describe(l) ??
            (delivered
                ? l.contactRequestDelivered
                : l.contactRequestSending(widget.request.name)),
        style: Theme.of(context).textTheme.bodySmall,
      ),
      const SizedBox(height: 8),
      TextField(
        controller: _text,
        onSubmitted: (_) => _send(),
        decoration: InputDecoration(
          hintText: l.contactRequestHint,
          suffixIcon: IconButton(
              tooltip: l.contactRequestHint,
              icon: const Icon(MoshIcons.send),
              onPressed: _send),
        ),
      ),
    ]);
  }
}
