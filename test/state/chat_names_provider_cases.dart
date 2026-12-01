import 'dart:async';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/chat_names/types.dart';
import 'package:mosh/src/state/chat_names_provider.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import '../support/scriptable_bridge.dart';

const _dm = ConversationRef(kind: ConversationKind.dm, id: 'session');

/// A container reading names from [bridge], with [chatNamesProvider] kept
/// alive for the test.
ProviderContainer _setup(ScriptableBridge bridge) {
  final container = ProviderContainer(
      overrides: [bridgeFacadeProvider.overrideWithValue(bridge)]);
  addTearDown(container.dispose);
  final subscription = container.listen(chatNamesProvider, (_, __) {});
  addTearDown(subscription.close);
  return container;
}

void main() {
  test('an old refresh cannot overwrite names after invalidation', () async {
    final bridge = ScriptableBridge();
    bridge.conversations.names['dm:session'] = 'Old';
    final container = _setup(bridge);
    await container.read(chatNamesProvider.future);
    final stale = Completer<ChatNameSnapshot>();
    bridge.respondNext(BridgeMethod.personalNames, stale.future);
    final refreshing = container.read(chatNamesProvider.notifier).refresh();
    bridge.conversations.names['dm:session'] = 'New';
    container.invalidate(chatNamesProvider);
    await container.read(chatNamesProvider.future);
    stale.complete(const ChatNameSnapshot(
        entries: [ChatNameEntry(conversationKey: 'dm:session', name: 'Old')],
        pending: false,
        canRename: true));
    await refreshing;
    expect(container.read(chatNamesProvider).requireValue.entries.single.name,
        'New');
  });

  group('personalChatRenameAvailableProvider', () {
    test('names the core lets you rename', () async {
      final container = _setup(ScriptableBridge());
      await container.read(chatNamesProvider.future);
      expect(container.read(personalChatRenameAvailableProvider), isTrue);
    });

    test('names the core does not let you rename', () async {
      final container = _setup(ScriptableBridge()
        ..respondNext(
            BridgeMethod.personalNames,
            Future.value(const ChatNameSnapshot(
                entries: [], pending: false, canRename: false))));
      await container.read(chatNamesProvider.future);
      expect(container.read(personalChatRenameAvailableProvider), isFalse);
    });

    test('names the core lets you rename while its own read is pending',
        () async {
      final container = _setup(ScriptableBridge()
        ..respondNext(
            BridgeMethod.personalNames,
            Future.value(const ChatNameSnapshot(
                entries: [], pending: true, canRename: true))));
      await container.read(chatNamesProvider.future);
      expect(container.read(personalChatRenameAvailableProvider), isTrue);
    });

    test('names still loading', () {
      final container = _setup(ScriptableBridge()
        ..respondNext(
            BridgeMethod.personalNames, Completer<ChatNameSnapshot>().future));
      expect(container.read(personalChatRenameAvailableProvider), isFalse);
    });

    test('names that failed to load', () async {
      final container =
          _setup(ScriptableBridge()..failAlways(BridgeMethod.personalNames));
      final failed = Completer<void>();
      container.listen(chatNamesProvider, (_, next) {
        if (next.hasError && !failed.isCompleted) failed.complete();
      });
      await failed.future;
      expect(container.read(personalChatRenameAvailableProvider), isFalse);
    });
  });

  group('personalChatNameProvider', () {
    test('a conversation with a personal name', () async {
      final bridge = ScriptableBridge();
      bridge.conversations.names['dm:session'] = 'Family';
      final container = _setup(bridge);
      await container.read(chatNamesProvider.future);
      expect(container.read(personalChatNameProvider(_dm)), 'Family');
    });

    test('a conversation named only under another kind', () async {
      final bridge = ScriptableBridge();
      bridge.conversations.names['channel:session'] = 'Family';
      final container = _setup(bridge);
      await container.read(chatNamesProvider.future);
      expect(container.read(personalChatNameProvider(_dm)), isNull);
    });
  });
}
