// The message request list (ADR 0056) as the app's poll and the owner's
// decisions refresh it.
import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/rust/contact_address/snapshot.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';
import 'package:mosh/src/state/gateway_provider.dart';

import '../support/scriptable_bridge.dart';

ContactRequestSnapshot _incoming(String id) => ContactRequestSnapshot(
      requestId: id,
      incoming: true,
      name: 'Боря',
      status: ContactRequestStatus.pending,
      messages: const [],
      createdMs: BigInt.zero,
    );

void main() {
  test('a poll that ends after a Delete does not bring the request back',
      () async {
    final bridge = ScriptableBridge()..seedContactRequests([_incoming('r1')]);
    final container = ProviderContainer(
        overrides: [bridgeFacadeProvider.overrideWithValue(bridge)]);
    addTearDown(container.dispose);
    final requests = container.read(contactRequestsProvider.notifier);
    await container.read(contactRequestsProvider.future);

    final stale = Completer<List<ContactRequestSnapshot>>();
    bridge.respondNext(BridgeMethod.listContactRequests, stale.future);
    final poll = requests.refresh(background: true);
    await requests.delete('r1');
    stale.complete([_incoming('r1')]);
    await poll;

    expect(container.read(contactRequestsProvider).value, isEmpty);
  });
}
