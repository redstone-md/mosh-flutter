import 'package:mosh/src/rust/plus/types.dart';

/// Whether [order] can still become a membership: its payment is awaited, or
/// it is paid and the period it bought has not ended. Past that end there is
/// nothing left to issue, so the card no longer shows the order and no flow
/// resumes it. A paid order that names no end counts as over.
bool plusOrderOpen(PlusOrder order) =>
    order.status == PlusPaymentStatus.awaitingPayment ||
    (order.expiresAtMs?.toInt() ?? 0) > DateTime.now().millisecondsSinceEpoch;
