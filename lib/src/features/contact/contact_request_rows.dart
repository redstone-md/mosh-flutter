import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;
import 'package:mosh/src/features/sessions/rail_compact.dart';
import 'package:mosh/src/features/sessions/rail_item.dart';
import 'package:mosh/src/features/shared/avatar.dart';
import 'package:mosh/src/gateway/conversation_target.dart'
    show ConversationKind;
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/rust/contact_address/snapshot.dart';
import 'package:mosh/src/state/contact_request_alerts_provider.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';

/// The chat list's "Requests" section: one row per message request, marked
/// as one, which opens it. Empty when there are none. It also keeps the
/// request notifications running for as long as the chat list lives.
class ContactRequestRows extends ConsumerWidget {
  const ContactRequestRows({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    ref.watch(contactRequestAlertsProvider);
    final requests = ref.watch(contactRequestsProvider).value ?? const [];
    if (requests.isEmpty) return const SizedBox.shrink();
    final l = AppLocalizations.of(context)!;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      if (!RailCompactScope.of(context))
        Padding(
            padding: const EdgeInsets.symmetric(
                vertical: MoshSpace.s1, horizontal: MoshSpace.s3),
            child: Text(l.chatListRequests,
                style: Theme.of(context)
                    .textTheme
                    .labelLarge!
                    .copyWith(color: MoshColors.of(context).onSurfaceMuted))),
      for (final request in requests)
        RailItem(
          key: ValueKey(request.requestId),
          kind: ConversationKind.dm,
          leading: Avatar(name: request.name, radius: 20),
          title: request.name,
          mark: l.contactRequestMark,
          subtitle: _subtitle(l, request),
          onTap: () => _open(context, ref, request),
        ),
      const RailDivider(),
    ]);
  }

  /// A sent request that became a chat opens that chat and leaves the
  /// list; any other opens the request.
  void _open(
      BuildContext context, WidgetRef ref, ContactRequestSnapshot request) {
    final chat = request.joinedChat;
    if (chat == null) {
      context.go(AppRoutes.requestFor(request.requestId));
      return;
    }
    context.go(AppRoutes.dmFor(chat));
    ref
        .read(contactRequestsProvider.notifier)
        .dismissJoined(request.requestId)
        .ignore();
  }

  String _subtitle(AppLocalizations l, ContactRequestSnapshot request) =>
      request.joinedChat != null
          ? l.contactRequestJoined
          : switch (request.status) {
              ContactRequestStatus.sending =>
                l.contactRequestSending(request.name),
              ContactRequestStatus.delivered => l.contactRequestDelivered,
              ContactRequestStatus.accepting =>
                l.contactRequestAccepting(request.name),
              ContactRequestStatus.pending =>
                request.messages.lastOrNull?.body ?? l.chatListRequests,
            };
}
