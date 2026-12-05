import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/src/gateway/conversation_target.dart'
    show ConversationKind;
import 'package:mosh/src/invite/invite_detection.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/rust/api/contact_address.dart' show ContactOpenResult;
import 'package:mosh/src/rust/org_runtime.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';
import 'package:mosh/src/rust/private_group_runtime.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';
import 'package:mosh/src/state/conversation_providers.dart'
    show conversationListProvider;
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;
import 'package:mosh/src/state/org_providers.dart';
import 'package:mosh/src/state/session_providers.dart';

/// Follows a pasted or scanned link of a detected kind: joins the chat,
/// group or organization, or opens the contact address, and returns the
/// route to show afterwards. A failure is thrown to the caller. It reads the
/// app's [container] rather than the asking widget's ref, so a join that
/// ends after the step is gone still refreshes the lists.
/// A link the camera read off the other person's screen. The contact was met
/// in person, so a chat or a request it opens starts trusted with the direct
/// path (MOSH-175); a contact QR's one-time secret then makes the owner trust
/// it too. A link typed, pasted, deep-linked or read from an image travels as
/// a plain string and is not trusted on either side.
final class InPersonLink {
  const InPersonLink(this.uri);

  final String uri;
}

class LinkJoiner {
  const LinkJoiner(this.container);

  final ProviderContainer container;

  Future<String> join(
          InviteDetectionKind kind, String uri, InviteFlowState flow,
          {required bool inPerson}) =>
      switch (kind) {
        InviteDetectionKind.dm => _acceptDm(uri, flow, inPerson),
        InviteDetectionKind.group => _joinGroup(uri, flow),
        InviteDetectionKind.org => _joinOrg(uri, flow),
        InviteDetectionKind.contact => _openContact(uri, flow, inPerson),
        InviteDetectionKind.empty ||
        InviteDetectionKind.unknown =>
          throw ArgumentError.value(kind, 'kind', 'no link to follow'),
      };

  Future<String> _acceptDm(
      String uri, InviteFlowState flow, bool inPerson) async {
    final snapshot = await container.read(bridgeFacadeProvider).acceptInvite(
          request: AcceptInviteRequest(
            inviteUri: uri,
            displayName: flow.senderDisplayName,
            listenPort: flow.listenPort,
            staticPeer: flow.staticPeer,
            inPerson: inPerson,
          ),
        );
    await container
        .read(conversationListProvider(ConversationKind.dm).notifier)
        .refresh();
    return AppRoutes.dmFor(snapshot.sessionId);
  }

  /// The request the contact link led to, or the chat an earlier request
  /// to the same address became.
  Future<String> _openContact(
      String link, InviteFlowState flow, bool inPerson) async {
    final opened = await container
        .read(contactRequestsProvider.notifier)
        .open(link, flow.senderDisplayName, inPerson: inPerson);
    return switch (opened) {
      ContactOpenResult(chatSessionId: final chat?) => AppRoutes.dmFor(chat),
      ContactOpenResult(request: final request?) =>
        AppRoutes.requestFor(request.requestId),
      _ => AppRoutes.sessions,
    };
  }

  Future<String> _joinGroup(String uri, InviteFlowState flow) async {
    // orgPubkey is null -- a paste/deep-link join is a direct group
    // invite, not an org group-offer.
    final snapshot = await container.read(bridgeFacadeProvider).joinGroup(
          request: JoinGroupRequest(
            inviteUri: uri,
            displayName: flow.senderDisplayName,
            orgPubkey: null,
            listenPort: flow.listenPort,
            staticPeer: flow.staticPeer,
          ),
        );
    await container
        .read(conversationListProvider(ConversationKind.group).notifier)
        .refresh();
    return AppRoutes.groupFor(snapshot.groupId);
  }

  // Orgs are a container, not a chat; there is no dedicated org screen
  // yet, so land on the sessions list (where leaving a channel or group
  // also returns).
  Future<String> _joinOrg(String uri, InviteFlowState flow) async {
    await container.read(bridgeFacadeProvider).joinOrg(
          request: JoinOrgRequest(
            bundleUri: uri,
            displayName: flow.senderDisplayName,
            listenPort: flow.listenPort,
            staticPeer: flow.staticPeer,
          ),
        );
    await container.read(orgsProvider.notifier).refresh();
    return AppRoutes.sessions;
  }
}
