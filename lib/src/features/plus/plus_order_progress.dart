import 'package:mosh/src/rust/plus/types.dart';

/// Whether [order] can still become a membership: its payment is awaited, or
/// it is paid and the period it bought has not ended. Past that end there is
/// nothing left to issue, so the card no longer shows the order and no flow
/// resumes or polls it. A paid order that names no end counts as over. [now]
/// is for a caller that keeps its own clock.
bool plusOrderOpen(PlusOrder order, {DateTime? now}) =>
    order.status == PlusPaymentStatus.awaitingPayment ||
    (order.expiresAtMs?.toInt() ?? 0) >
        (now ?? DateTime.now()).millisecondsSinceEpoch;
