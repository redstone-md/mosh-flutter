// PendingInvitesNotifier on the bridge double: what each method returns and
// what the saved list, the DM list and the chat's snapshot show afterwards.
// The order of saved invitations (newest first) is native's, played by the
// double; the notifier only lists what native answers.
library;

import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';
import 'package:mosh/src/state/conversation_providers.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import 'package:mosh/src/state/pending_invites_provider.dart';
import 'package:mosh/src/state/session_providers.dart'
    show activeSessionProvider;

import '../support/scriptable_bridge.dart';
import '../support/scriptable_gateway.dart';

InviteCreated _invite(String id) => InviteCreated(
    inviteUri: 'mosh://invite?session=$id',
    sessionId: id,
    meshId: 'mesh',
    fingerprint: 'aabbccdd',
    listenAddress: '127.0.0.1:8765');

final _alice = _invite('alice');
final _bob = _invite('bob');

typedef _Setup = ({
  ProviderContainer container,
  ScriptableBridge bridge,
  PendingInvitesNotifier invitations,
});

/// A container over doubles that share one runtime with [saved] invitations,
/// its saved list loaded and kept alive.
Future<_Setup> _setup(List<InviteCreated> saved) async {
  final gateway = ScriptableGateway();
  final bridge = ScriptableBridge(conversations: gateway.conversations)
    ..seedPendingInvites(saved);
  final container = ProviderContainer(overrides: [
    gatewayProvider.overrideWithValue(gateway),
    bridgeFacadeProvider.overrideWithValue(bridge),
  ]);
  addTearDown(container.dispose);
  container.listen(pendingInvitesProvider, (_, __) {});
  await container.read(pendingInvitesProvider.future);
  return (
    container: container,
    bridge: bridge,
    invitations: container.read(pendingInvitesProvider.notifier),
  );
}

List<InviteCreated>? _saved(ProviderContainer container) =>
    container.read(pendingInvitesProvider).value;

Future<List<String>> _dmIds(ProviderContainer container) async {
  final list = await container
      .read(conversationListProvider(ConversationKind.dm).future);
  return [for (final s in sessionsOf(list)) s.sessionId];
}

/// Native forgets [invite] the way a counterpart joining it would.
void _usedNatively(ScriptableBridge bridge, InviteCreated invite) {
  bridge.conversations.pendingInvites.remove(invite.sessionId);
  bridge.conversations.hiddenSessions.remove(invite.sessionId);
}

void main() {
  group('PendingInvitesNotifier', () {
    group('build', () {
      test('two saved invitations', () async {
        final (:container, bridge: _, invitations: _) =
            await _setup([_alice, _bob]);

        expect(_saved(container), [_alice, _bob]);
      });
    });

    group('refresh', () {
      test('an invitation native dropped', () async {
        final (:container, :bridge, :invitations) =
            await _setup([_alice, _bob]);
        _usedNatively(bridge, _alice);

        await invitations.refresh();

        expect(_saved(container), [_bob]);
      });

      test('a second refresh while one reads reads once more', () async {
        final (:container, :bridge, :invitations) = await _setup([_alice]);
        final firstRead = Completer<List<InviteCreated>>();
        bridge.respondNext(BridgeMethod.listPendingInvites, firstRead.future);

        final first = invitations.refresh();
        bridge.seedPendingInvites([_bob]);
        final second = invitations.refresh();
        firstRead.complete([_alice]);
        await Future.wait([first, second]);

        expect(_saved(container), [_alice, _bob]);
      });

      test('a background refresh while one reads joins it', () async {
        final (:container, :bridge, :invitations) = await _setup([_alice]);
        final firstRead = Completer<List<InviteCreated>>();
        bridge.respondNext(BridgeMethod.listPendingInvites, firstRead.future);

        final first = invitations.refresh();
        bridge.seedPendingInvites([_bob]);
        final background = invitations.refresh(background: true);
        firstRead.complete([_alice]);
        await Future.wait([first, background]);

        expect(_saved(container), [_alice]);
      });

      test('the DM list reading again', () async {
        final (:container, :bridge, invitations: _) = await _setup([_alice]);
        _usedNatively(bridge, _alice);

        await container
            .read(conversationListProvider(ConversationKind.dm).notifier)
            .refresh();
        await pumpEventQueue();

        expect(_saved(container), isEmpty);
      });
    });

    group('replace', () {
      test('a saved invitation', () async {
        final (:container, bridge: _, :invitations) =
            await _setup([_alice, _bob]);
        final chat =
            container.listen(activeSessionProvider('alice'), (_, __) {});
        addTearDown(chat.close);
        await container.read(activeSessionProvider('alice').future);
        final replaced = InviteCreated(
            inviteUri: 'mosh://invite?session=alice&revision=1',
            sessionId: 'alice',
            meshId: 'mesh',
            fingerprint: 'aabbccdd',
            listenAddress: '127.0.0.1:8765');

        expect(await invitations.replace('alice'), replaced);
        expect(_saved(container), [replaced, _bob]);
        expect(
            (await container.read(activeSessionProvider('alice').future))
                .inviteUri,
            replaced.inviteUri);
      });

      test('native refusing', () async {
        final (:container, :bridge, :invitations) = await _setup([_alice]);
        bridge.failNext(BridgeMethod.replaceInvite,
            error: StateError('replace failed'));

        await expectLater(
            invitations.replace('alice'), throwsA(isA<StateError>()));
        expect(_saved(container), [_alice]);
      });
    });

    group('delete', () {
      test('an unused invitation', () async {
        final (:container, bridge: _, :invitations) =
            await _setup([_alice, _bob]);

        expect(await invitations.delete('alice'), isTrue);
        expect(_saved(container), [_bob]);
      });

      test('an invitation someone used meanwhile', () async {
        final (:container, :bridge, :invitations) = await _setup([_alice]);
        await _dmIds(container);
        _usedNatively(bridge, _alice);

        expect(await invitations.delete('alice'), isFalse);
        expect(_saved(container), isEmpty);
        expect(await _dmIds(container), ['alice']);
      });

      test('native failing still re-reads the saved list', () async {
        final (:container, :bridge, :invitations) =
            await _setup([_alice, _bob]);
        bridge.failNext(BridgeMethod.deletePendingInvite,
            error: StateError('delete failed'));
        _usedNatively(bridge, _bob);

        await expectLater(
            invitations.delete('alice'), throwsA(isA<StateError>()));
        expect(_saved(container), [_alice]);
      });
    });

    group('open', () {
      test('a saved invitation', () async {
        final (:container, :bridge, :invitations) = await _setup([_alice]);
        await _dmIds(container);

        expect(await invitations.open('alice'),
            bridge.conversations.sessions['alice']);
        expect(_saved(container), isEmpty);
        expect(await _dmIds(container), ['alice']);
      });

      test('native failing', () async {
        final (:container, :bridge, :invitations) = await _setup([_alice]);
        bridge.failNext(BridgeMethod.openSession,
            error: StateError('open failed'));

        await expectLater(
            invitations.open('alice'), throwsA(isA<StateError>()));
        expect(_saved(container), [_alice]);
      });
    });
  });
}
