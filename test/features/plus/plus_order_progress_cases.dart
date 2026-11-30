// Pure tests for where an order stands on its way to a membership
// (lib/src/features/plus/plus_order_progress.dart), at a fixed clock.
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/features/plus/plus_order_progress.dart';
import 'package:mosh/src/rust/plus/recovery_types.dart';
import 'package:mosh/src/rust/plus/types.dart';

final _now = DateTime.utc(2026, 11, 30, 12);
final _nowMs = _now.millisecondsSinceEpoch;

PlusOrder _order(PlusPaymentStatus status,
        {int? endMs, String id = 'order-1', String? accessToken}) =>
    PlusOrder(
      id: id,
      network: 'solana-mainnet',
      product: 'plus-30d',
      mint: 'mint-1',
      recipient: 'recipient-1',
      amountAtomic: '2575',
      reference: 'reference-1',
      status: status,
      paymentUri: 'solana:recipient-1',
      accessToken: accessToken,
      expiresAtMs: endMs == null ? null : BigInt.from(endMs),
    );

/// An awaited payment the card can read: it carries its access token.
PlusOrder _awaited(String id) =>
    _order(PlusPaymentStatus.awaitingPayment, id: id, accessToken: 'token-$id');

PlusSnapshot _snapshot(List<PlusOrder> orders,
        {List<String>? unissued, List<PlusOrder> recovering = const []}) =>
    PlusSnapshot(
      active: false,
      visible: false,
      peerBadges: const [],
      orders: orders,
      unissuedOrderIds: unissued ?? [for (final order in orders) order.id],
      recovery: recovering.isEmpty
          ? null
          : PlusRecoverySession(
              id: 'recovery-1',
              pollToken: 'poll-1',
              publicKeyB64: 'key-1',
              code: 'ABCD',
              expiresAtMs: BigInt.from(_nowMs + 60000),
              orders: recovering,
              completedOrders: 0,
            ),
    );

void main() {
  group('plusOrderOpen', () {
    test('an awaited payment whose end has passed', () {
      final order =
          _order(PlusPaymentStatus.awaitingPayment, endMs: _nowMs - 1);
      expect(plusOrderOpen(order, now: _now), true);
    });

    test('a paid order that names no end yet', () {
      expect(plusOrderOpen(_order(PlusPaymentStatus.paid), now: _now), true);
    });

    test('a paid order whose end is a moment away', () {
      final order = _order(PlusPaymentStatus.paid, endMs: _nowMs + 1);
      expect(plusOrderOpen(order, now: _now), true);
    });

    test('a paid order whose end is now', () {
      final order = _order(PlusPaymentStatus.paid, endMs: _nowMs);
      expect(plusOrderOpen(order, now: _now), false);
    });

    test('a paid order whose end has passed', () {
      final order = _order(PlusPaymentStatus.paid, endMs: _nowMs - 1);
      expect(plusOrderOpen(order, now: _now), false);
    });
  });

  group('plusOrderAwaitsBilling', () {
    test('an awaited payment that names an end', () {
      final order =
          _order(PlusPaymentStatus.awaitingPayment, endMs: _nowMs + 1);
      expect(plusOrderAwaitsBilling(order), true);
    });

    test('a paid order that names no end yet', () {
      expect(plusOrderAwaitsBilling(_order(PlusPaymentStatus.paid)), true);
    });

    test('a paid order that names its end', () {
      final order = _order(PlusPaymentStatus.paid, endMs: _nowMs + 1);
      expect(plusOrderAwaitsBilling(order), false);
    });
  });

  group('plusOrderIssuable', () {
    test('a paid order whose end is a moment away', () {
      final order = _order(PlusPaymentStatus.paid, endMs: _nowMs + 1);
      expect(plusOrderIssuable(order, now: _now), true);
    });

    test('an awaited payment that names an end', () {
      final order =
          _order(PlusPaymentStatus.awaitingPayment, endMs: _nowMs + 1);
      expect(plusOrderIssuable(order, now: _now), false);
    });

    test('a paid order that names no end yet', () {
      expect(
          plusOrderIssuable(_order(PlusPaymentStatus.paid), now: _now), false);
    });

    test('a paid order whose end is now', () {
      final order = _order(PlusPaymentStatus.paid, endMs: _nowMs);
      expect(plusOrderIssuable(order, now: _now), false);
    });
  });

  group('plusPendingOrders', () {
    test('an unissued order that carries its token', () {
      final order = _awaited('order-1');
      expect(plusPendingOrders(_snapshot([order]), now: _now), [order]);
    });

    test('two unissued orders keep their order', () {
      final first = _awaited('order-1');
      final second = _awaited('order-2');
      expect(plusPendingOrders(_snapshot([first, second]), now: _now),
          [first, second]);
    });

    test('an order already issued', () {
      final snapshot = _snapshot([_awaited('order-1')], unissued: []);
      expect(plusPendingOrders(snapshot, now: _now), <PlusOrder>[]);
    });

    test('an order without its access token', () {
      final snapshot = _snapshot([_order(PlusPaymentStatus.awaitingPayment)]);
      expect(plusPendingOrders(snapshot, now: _now), <PlusOrder>[]);
    });

    test('an order a recovery holds', () {
      final order = _awaited('order-1');
      final snapshot = _snapshot([order], recovering: [order]);
      expect(plusPendingOrders(snapshot, now: _now), <PlusOrder>[]);
    });

    test('a recovery that holds another order', () {
      final order = _awaited('order-1');
      final snapshot = _snapshot([order], recovering: [_awaited('order-2')]);
      expect(plusPendingOrders(snapshot, now: _now), [order]);
    });

    test('a paid order whose period has ended', () {
      final order = _order(PlusPaymentStatus.paid,
          endMs: _nowMs - 1, accessToken: 'token-1');
      expect(plusPendingOrders(_snapshot([order]), now: _now), <PlusOrder>[]);
    });
  });
}
