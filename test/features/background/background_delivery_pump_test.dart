import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/background/android_background_calls.dart';
import 'package:mosh/src/features/background/background_commands.dart';
import 'package:mosh/src/features/background/background_delivery_pump.dart';
import 'package:mosh/src/platform/android_waiting_platform.dart';
import 'package:mosh/src/rust/api/conversation.dart';
import 'package:mosh/src/rust/persistence/background_delivery.dart';

/// One queued message request, without the Rust runtime.
class _Commands extends BackgroundCommands {
  _Commands(this.queue);
  final List<BackgroundNotification> queue;
  final acknowledged = <String>[];

  @override
  Future<List<BackgroundNotification>> pending() async => [...queue];

  @override
  Future<void> acknowledge(BackgroundNotification entry) async {
    acknowledged.add(entry.id);
    queue.remove(entry);
  }
}

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  late List<Map<Object?, Object?>> published;

  setUp(() {
    published = [];
    binding.defaultBinaryMessenger
        .setMockMethodCallHandler(AndroidWaitingPlatform.channel, (call) async {
      if (call.method != 'publishNotification') return null;
      published.add(call.arguments as Map<Object?, Object?>);
      return 'posted';
    });
  });
  tearDown(() => binding.defaultBinaryMessenger
      .setMockMethodCallHandler(AndroidWaitingPlatform.channel, null));

  test('a message request is published as one, naming no one', () async {
    final request = BackgroundNotification(
      id: 'background-request-${'a' * 32}',
      revision: BigInt.one,
      target: const BridgeConversationRef(
          kind: BridgeConversationKind.dm, id: 'request'),
      occurrenceId: 'request',
      sentAtMs: BigInt.zero,
      messageCount: 1,
      request: true,
    );
    final commands = _Commands([request]);
    final platform = AndroidWaitingPlatform();
    addTearDown(platform.dispose);
    final pump = BackgroundDeliveryPump(
        commands, platform, AndroidBackgroundCalls(commands, platform));

    await pump.flush();

    expect(published, [
      {'kind': 'request', 'id': request.id, 'revision': 1},
    ]);
    expect(commands.acknowledged, [request.id]);
  });

  // A message for the chat the user is reading needs no alert; one for any
  // other chat, or with the app lock over Mosh, alerts as in the background.
  test('only the chat on screen stays silent while Mosh is open', () async {
    BackgroundNotification message(String letter, String chat) =>
        BackgroundNotification(
          id: 'background-${letter * 32}',
          revision: BigInt.one,
          target:
              BridgeConversationRef(kind: BridgeConversationKind.dm, id: chat),
          occurrenceId: chat,
          sentAtMs: BigInt.zero,
          messageCount: 1,
          text: 'hello',
          request: false,
        );
    final open = message('a', 'open'), other = message('b', 'other');
    final commands = _Commands([open, other]);
    final platform = AndroidWaitingPlatform();
    addTearDown(platform.dispose);
    final pump = BackgroundDeliveryPump(
        commands, platform, AndroidBackgroundCalls(commands, platform))
      ..onScreen = (target) => target.id == 'open';

    await pump.flush();

    expect(published.map((sent) => sent['id']), [other.id]);
    expect(commands.acknowledged, [open.id, other.id]);

    commands.queue.add(open);
    pump.onScreen = (_) => false;
    await pump.flush();

    expect(published.map((sent) => sent['id']), [other.id, open.id],
        reason: 'the app lock covers the chat: it alerts');
  });
}
