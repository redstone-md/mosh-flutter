import 'package:mosh/src/rust/plus/types.dart';

/// Whether [order] can still become a membership: its payment is awaited, or
/// it is paid and the period it bought has not ended. Past that end there is
/// nothing left to issue, so the card no longer shows the order and no flow
/// resumes or polls it. An end that is not known yet is not a lapsed one: a
/// paid order that names none stays open. [now] is for a caller that keeps
/// its own clock.
bool plusOrderOpen(PlusOrder order, {DateTime? now}) {
  final end = order.expiresAtMs;
  return order.status == PlusPaymentStatus.awaitingPayment ||
      end == null ||
      end.toInt() > (now ?? DateTime.now()).millisecondsSinceEpoch;
}

/// Whether billing still owes [order] an answer: its payment is awaited, or
/// it is paid and billing has not named the end of its period yet. Such an
/// order is read from billing again before anything else is done with it.
bool plusOrderAwaitsBilling(PlusOrder order) =>
    order.status == PlusPaymentStatus.awaitingPayment ||
    order.expiresAtMs == null;

/// Whether [order] can be issued now: it is paid, it names the end of its
/// period, which the certificate is made out to, and that end has not come.
bool plusOrderIssuable(PlusOrder order, {DateTime? now}) =>
    order.status != PlusPaymentStatus.awaitingPayment &&
    order.expiresAtMs != null &&
    plusOrderOpen(order, now: now);

/// The orders the card shows as payments under way: each is not issued yet,
/// carries the access token it is read with, is not part of a recovery
/// (which shows its own), and is still open. [now] is for a caller that
/// keeps its own clock.
List<PlusOrder> plusPendingOrders(PlusSnapshot snapshot, {DateTime? now}) {
  final recoveryIds =
      snapshot.recovery?.orders.map((order) => order.id).toSet() ?? <String>{};
  return [
    for (final order in snapshot.orders)
      if (snapshot.unissuedOrderIds.contains(order.id) &&
          order.accessToken != null &&
          !recoveryIds.contains(order.id) &&
          plusOrderOpen(order, now: now))
        order
  ];
}
