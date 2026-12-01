import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/wake/wake_previews.dart';
import 'package:mosh/src/rust/conversation/wake/preview.dart';

void main() {
  group('wakePreviewsJson', () {
    test('a direct chat', () {
      const chat = PreviewChat(chatId: 's1', name: 'Alice', keys: ['k2', 'k1']);
      expect(jsonDecode(wakePreviewsJson([chat])), [
        {
          'chat': 's1',
          'name': 'Alice',
          'keys': ['k2', 'k1']
        },
      ]);
    });

    test('a group with its members', () {
      const group = PreviewChat(
          chatId: 'g1',
          name: 'Hikes',
          keys: ['g'],
          members: [PreviewMember(key: 'm', name: 'Cleo')]);
      expect(jsonDecode(wakePreviewsJson([group])), [
        {
          'chat': 'g1',
          'name': 'Hikes',
          'keys': ['g'],
          'members': [
            {'key': 'm', 'name': 'Cleo'}
          ]
        },
      ]);
    });

    test('no chats', () {
      expect(wakePreviewsJson([]), '[]');
    });
  });

  group('WakePreviews', () {
    group('sync', () {
      test('chats read the same twice, then with a new key', () async {
        var chats = [
          const PreviewChat(chatId: 's1', name: 'Alice', keys: ['k2', 'k1']),
        ];
        final saved = <String>[];
        final previews = WakePreviews(
            read: () async => chats, save: (json) async => saved.add(json));

        await previews.sync();
        await previews.sync();
        chats = [
          const PreviewChat(chatId: 's1', name: 'Alice', keys: ['k3', 'k2']),
        ];
        await previews.sync();

        expect(saved.map(jsonDecode), [
          [
            {
              'chat': 's1',
              'name': 'Alice',
              'keys': ['k2', 'k1']
            },
          ],
          [
            {
              'chat': 's1',
              'name': 'Alice',
              'keys': ['k3', 'k2']
            },
          ],
        ]);
      });

      // The extension keeps the old keys until a write lands.
      test('a write that failed, then one that lands', () async {
        var fail = true;
        final saved = <String>[];
        final previews = WakePreviews(
            read: () async => [
                  const PreviewChat(chatId: 's1', name: 'A', keys: ['k'])
                ],
            save: (json) async {
              if (fail) throw StateError('keychain');
              saved.add(json);
            });

        await expectLater(previews.sync(), throwsStateError);
        fail = false;
        await previews.sync();

        expect(saved, hasLength(1));
      });
    });
  });
}
