import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/plus/plus_mainnet_flow.dart';
import 'package:mosh/src/rust/plus/types.dart';
import '../../support/plus/mainnet_fakes.dart';

void main() {
  test('a fresh visible checkout registers its series before enabling purchase',
      () async {
    final native = FreshCheckoutCommands();
    final billing = BudgetBilling();
    final updates = <PlusSnapshot>[];
    final flow = PlusMainnetFlow(
        commands: native,
        client: billing,
        catalog: () async => throw StateError('catalog not needed'),
        alive: () => true,
        update: updates.add);
    await flow.refresh(native.current, automatic: true);
    expect(billing.registrations, 1);
    expect(updates.last.checkoutReady, true);
    await flow.refresh(native.current, automatic: true);
    expect(billing.registrations, 1);
  });

  test('automatic billing checks require a visible checkout, back off and stop',
      () async {
    final native = MainnetTestCommands();
    await native.saveOrder(mainnetOrder);
    final billing = BudgetBilling();
    var now = DateTime.utc(2026, 10, 19);
    var visible = false;
    final flow = PlusMainnetFlow(
        commands: native,
        client: billing,
        catalog: () async => throw StateError('catalog not needed'),
        alive: () => true,
        update: (_) {},
        now: () => now,
        checkoutVisible: () => visible);
    Future<void> tick() => flow.refresh(native.current, automatic: true);
    await tick();
    expect(billing.checks, 0);
    visible = true;
    await tick();
    await tick();
    expect(billing.checks, 1);
    now = now.add(const Duration(seconds: 5));
    await tick();
    expect(billing.checks, 2);
    now = now.add(const Duration(minutes: 2));
    await tick();
    now = now.add(const Duration(seconds: 5));
    await tick();
    expect(billing.checks, 3);
    now = now.add(const Duration(seconds: 30));
    await tick();
    expect(billing.checks, 4);
    expect(billing.schedules, 1);
    now = now.add(const Duration(minutes: 20));
    await tick();
    expect(billing.checks, 4);
    // A user can still check a late payment after automatic polling stops.
    await flow.refresh(native.current);
    expect(billing.checks, 5);
    expect(billing.schedules, 2);
  });

  test('an idle subscriber refreshes native state without calling billing',
      () async {
    final native = MainnetTestCommands()..reservedUntil = BigInt.zero;
    final billing = BudgetBilling();
    final flow = PlusMainnetFlow(
        commands: native,
        client: billing,
        catalog: () async => throw StateError('catalog not needed'),
        alive: () => true,
        update: (_) {});
    await flow.refresh(native.current, automatic: true);
    expect(billing.checks, 0);
    expect(billing.schedules, 0);
  });

  // The flow reads an order's period against its own clock. A paid order
  // past its period is never issued, so it is no work to poll for; one
  // inside its period is resumed up to its issuance.
  for (final (name, period, resumed) in [
    ('past its period', const Duration(days: -1), false),
    ('inside its period', const Duration(days: 1), true),
  ]) {
    test('a paid order $name ${resumed ? 'is' : 'is not'} resumed', () async {
      final now = DateTime.utc(2026, 10, 19);
      final native = _IssuingCommands()
        ..reservedUntil = BigInt.from(
            now.add(const Duration(days: 60)).millisecondsSinceEpoch)
        ..pending =
            _paidOrder(BigInt.from(now.add(period).millisecondsSinceEpoch));
      final billing = _IssuingBilling();
      final flow = PlusMainnetFlow(
          commands: native,
          client: billing,
          catalog: () async => throw StateError('catalog not needed'),
          alive: () => true,
          update: (_) {},
          now: () => now);
      await flow.refresh(native.current, automatic: true);
      expect(native.reads > 0, resumed);
      expect(billing.issued, resumed ? ['blind'] : isEmpty);
      expect(native.signatures, resumed ? ['signed'] : isEmpty);
      expect(billing.checks, 0);
    });
  }

  // Billing may call an order paid before it knows the period. Such an order
  // is asked for again on every due tick until the period arrives.
  test('a paid order is issued once billing names its period', () async {
    final now = DateTime.utc(2026, 10, 19);
    final native = _IssuingCommands()
      ..reservedUntil =
          BigInt.from(now.add(const Duration(days: 60)).millisecondsSinceEpoch)
      ..pending = _paidOrder(null);
    final billing = _IssuingBilling()
      ..periodEnd = now.add(const Duration(days: 30)).millisecondsSinceEpoch;
    final flow = PlusMainnetFlow(
        commands: native,
        client: billing,
        catalog: () async => throw StateError('catalog not needed'),
        alive: () => true,
        update: (_) {},
        now: () => now);
    await flow.refresh(native.current, automatic: true);
    expect(billing.checks, 1);
    expect(native.pending!.expiresAtMs, BigInt.from(billing.periodEnd!));
    expect(billing.issued, ['blind']);
    expect(native.signatures, ['signed']);
  });

  test('a paid order whose period billing does not know yet waits its turn',
      () async {
    var now = DateTime.utc(2026, 10, 19);
    final native = _IssuingCommands()
      ..reservedUntil =
          BigInt.from(now.add(const Duration(days: 60)).millisecondsSinceEpoch)
      ..pending = _paidOrder(null);
    final billing = _IssuingBilling();
    final flow = PlusMainnetFlow(
        commands: native,
        client: billing,
        catalog: () async => throw StateError('catalog not needed'),
        alive: () => true,
        update: (_) {},
        now: () => now);
    Future<void> tick() => flow.refresh(native.current, automatic: true);
    await tick();
    await tick();
    expect(billing.checks, 1);
    now = now.add(const Duration(seconds: 5));
    await tick();
    expect(billing.checks, 2);
    expect(billing.issued, isEmpty);
    expect(native.pending!.status, PlusPaymentStatus.paid);
  });

  for (final cachedTail in [null, BigInt.one]) {
    test(
        'synced issued purchases refresh a missing or outdated reserved tail ($cachedTail)',
        () async {
      final native = SyncedCheckoutCommands()..reservedUntil = cachedTail;
      final billing = BudgetBilling()..reservedUntil = native.expiry.toInt();
      var visible = false;
      final flow = PlusMainnetFlow(
          commands: native,
          client: billing,
          catalog: () async => throw StateError('catalog not needed'),
          alive: () => true,
          update: (_) {},
          checkoutVisible: () => visible);
      await flow.refresh(native.current, automatic: true);
      expect(billing.schedules, 0);
      visible = true;
      await flow.refresh(native.current, automatic: true);
      expect(native.current.reservedUntilMs, native.expiry);
      expect(billing.schedules, 1);
      await flow.refresh(native.current, automatic: true);
      expect(billing.schedules, 1);
      expect(billing.checks, 0);
    });
  }
}

class BudgetBilling extends MainnetTestBilling {
  int registrations = 0;
  int checks = 0;
  int schedules = 0;
  int reservedUntil = 0;
  @override
  Future<Map<String, dynamic>> registerSeries(PlusSeries series) async {
    registrations++;
    return {'id': series.id, 'access_token': series.accessToken};
  }

  @override
  Future<Map<String, dynamic>> refresh(PlusOrder order) async {
    checks++;
    return mainnetOrder;
  }

  @override
  Future<Map<String, dynamic>> schedule(PlusSeries series) async {
    schedules++;
    return {'id': series.id, 'reserved_until_ms': reservedUntil};
  }
}

/// A device that may issue its pending order. It counts the native reads a
/// refresh makes, none when nothing is polled, and keeps what it completes.
class _IssuingCommands extends MainnetTestCommands {
  int reads = 0;
  final signatures = <String>[];
  @override
  PlusSnapshot get current => PlusSnapshot(
      active: true,
      visible: true,
      expiresAtMs: expiry,
      peerBadges: const [],
      series: mainnetSeries,
      seriesRegistered: true,
      checkoutReady: true,
      orders: [pending!],
      reservedUntilMs: reservedUntil,
      unissuedOrderIds: [pending!.id],
      issuableOrderIds: [pending!.id]);
  @override
  Future<PlusSnapshot> snapshot() {
    reads++;
    return super.snapshot();
  }

  /// Billing's word on the pending order: paid, with the period it names.
  @override
  Future<PlusSnapshot> saveOrder(Map<String, dynamic> order) async {
    final end = order['expires_at_ms'] as int?;
    pending = _paidOrder(end == null ? null : BigInt.from(end));
    return current;
  }

  @override
  Future<String> prepareOrder(String id) async => 'blind';
  @override
  Future<PlusSnapshot> completeOrder(String id, String signature) async {
    signatures.add(signature);
    return current;
  }
}

class _IssuingBilling extends BudgetBilling {
  final issued = <String>[];

  /// The end of the paid period, once billing knows it.
  int? periodEnd;
  @override
  Future<Map<String, dynamic>> refresh(PlusOrder order) async {
    checks++;
    return {...mainnetOrder, 'status': 'paid', 'expires_at_ms': periodEnd};
  }

  @override
  Future<Map<String, dynamic>> issue(PlusOrder order, String blinded) async {
    issued.add(blinded);
    return {'blind_signature_b64': 'signed'};
  }
}

PlusOrder _paidOrder(BigInt? periodEnd) => PlusOrder(
    id: mainnetOrder['id'] as String,
    network: 'solana-mainnet',
    product: 'mosh-plus-supporter-30d',
    mint: mainnetOrder['mint'] as String,
    recipient: mainnetOrder['recipient'] as String,
    amountAtomic: mainnetOrder['amount_atomic'] as String,
    reference: mainnetOrder['reference'] as String,
    status: PlusPaymentStatus.paid,
    paymentUri: mainnetOrder['payment_uri'] as String,
    accessToken: mainnetOrder['access_token'] as String,
    expiresAtMs: periodEnd);

class SyncedCheckoutCommands extends MainnetTestCommands {
  @override
  PlusSnapshot get current => PlusSnapshot(
      active: true,
      visible: true,
      peerBadges: const [],
      series: mainnetSeries,
      seriesRegistered: true,
      checkoutReady: true,
      reservedUntilMs: reservedUntil,
      orders: [
        PlusOrder(
            id: 'synced-issued',
            network: 'solana-mainnet',
            product: 'mosh-plus-supporter-30d',
            mint: mainnetOrder['mint'] as String,
            recipient: mainnetOrder['recipient'] as String,
            amountAtomic: mainnetOrder['amount_atomic'] as String,
            reference: mainnetOrder['reference'] as String,
            status: PlusPaymentStatus.issued,
            paymentUri: mainnetOrder['payment_uri'] as String,
            expiresAtMs: expiry),
      ]);
}

class FreshCheckoutCommands extends MainnetTestCommands {
  bool registered = false;
  @override
  PlusSnapshot get current => PlusSnapshot(
      active: false,
      visible: false,
      peerBadges: const [],
      canInitializeSeries: !registered,
      seriesRegistered: registered,
      checkoutReady: registered,
      series: registered ? mainnetSeries : null,
      reservedUntilMs: reservedUntil);
  @override
  Future<PlusSeries> prepareSeries() async => mainnetSeries;
  @override
  Future<PlusSnapshot> confirmSeries(String id) async {
    registered = true;
    return current;
  }
}
