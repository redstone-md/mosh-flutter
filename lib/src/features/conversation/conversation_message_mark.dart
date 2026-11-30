import 'package:mosh/src/features/conversation/conversation_snapshot.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/outbound_delivery.dart';

/// What stands beside a message's time: on one the user sent, the delivery
/// ticks in a DM, or the mark of a failure in their place.
class DeliveryMark {
  const DeliveryMark(this.message, this.kind);

  final ConversationMessage message;
  final ConversationKind kind;

  /// What became of the message. An authenticated read receipt also proves
  /// delivery, including files whose offer does not use the text outbox's
  /// delivery acknowledgements.
  MessageDeliveryStatus? get status => message.read == true
      ? MessageDeliveryStatus.delivered
      : message.deliveryStatus;

  bool get failed => message.own && status == MessageDeliveryStatus.failed;

  bool get ticks =>
      message.own && kind == ConversationKind.dm && status != null && !failed;

  /// Whether anything stands beside the time.
  bool get shown => ticks || failed;
}
