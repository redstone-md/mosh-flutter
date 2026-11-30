// Pure tests for where an order stands on its way to a membership
// (lib/src/features/plus/plus_order_progress.dart), at a fixed clock.
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/features/plus/plus_order_progress.dart';
import 'package:mosh/src/rust/plus/types.dart';

final _now = DateTime.utc(2026, 11, 30, 12);
final _nowMs = _now.millisecondsSinceEpoch;

PlusOrder _order(PlusPaymentStatus status, {int? endMs}) => PlusOrder(
      id: 'order-1',
      network: 'solana-mainnet',
      product: 'plus-30d',
      mint: 'mint-1',
      recipient: 'recipient-1',
      amountAtomic: '2575',
      reference: 'reference-1',
      status: status,
      paymentUri: 'solana:recipient-1',
      expiresAtMs: endMs == null ? null : BigInt.from(endMs),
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
}
