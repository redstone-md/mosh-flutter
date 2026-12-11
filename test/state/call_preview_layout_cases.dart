import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/state/call_preview_layout_provider.dart';

import '../support/call_preview.dart';

const _topLeft =
    CallPreviewLayout(corner: CallPreviewCorner.topLeft, share: 0.25);

/// Each store the round trips run against, built fresh per test.
final _stores = <String, Future<CallPreviewLayoutStore> Function()>{
  'CallPreviewLayoutStore': () async {
    final dir = await Directory.systemTemp.createTemp('mosh-call-preview-');
    addTearDown(() => dir.delete(recursive: true));
    return CallPreviewLayoutStore(dir);
  },
  'MemoryCallPreviewLayoutStore': () async => MemoryCallPreviewLayoutStore(),
};

/// The notifier over [store], with what it logs collected in the returned
/// list.
(CallPreviewLayoutNotifier, ProviderContainer, List<String>) _setup(
    MemoryCallPreviewLayoutStore store) {
  final container = ProviderContainer(
      overrides: [callPreviewLayoutStoreProvider.overrideWithValue(store)]);
  addTearDown(container.dispose);
  final logs = <String>[];
  final print = debugPrint;
  debugPrint = (message, {wrapWidth}) => logs.add(message ?? '');
  addTearDown(() => debugPrint = print);
  return (container.read(callPreviewLayoutProvider.notifier), container, logs);
}

void main() {
  group('CallPreviewLayout', () {
    group('fromJson', () {
      test('every field set', () {
        expect(CallPreviewLayout.fromJson({'corner': 'topLeft', 'share': 0.25}),
            _topLeft);
      });

      test('no fields', () {
        expect(CallPreviewLayout.fromJson({}), const CallPreviewLayout());
      });

      test('an unknown corner', () {
        expect(CallPreviewLayout.fromJson({'corner': 'middle', 'share': 0.25}),
            const CallPreviewLayout(share: 0.25));
      });

      test('a whole-number share', () {
        expect(CallPreviewLayout.fromJson({'share': 1}),
            const CallPreviewLayout(share: 1));
      });

      test('a share of zero', () {
        expect(CallPreviewLayout.fromJson({'share': 0}),
            const CallPreviewLayout());
      });

      test('a negative share', () {
        expect(CallPreviewLayout.fromJson({'share': -1}),
            const CallPreviewLayout());
      });

      test('an infinite share', () {
        expect(CallPreviewLayout.fromJson({'share': double.infinity}),
            const CallPreviewLayout());
      });

      test('a share that is not a number', () {
        expect(CallPreviewLayout.fromJson({'share': 'big'}),
            const CallPreviewLayout());
      });
    });

    test('toJson', () {
      expect(_topLeft.toJson(), {'corner': 'topLeft', 'share': 0.25});
    });
  });

  for (final MapEntry(key: name, value: open) in _stores.entries) {
    group(name, () {
      group('layout round trip', () {
        test('nothing written', () async {
          final store = await open();
          expect(store.read(), const CallPreviewLayout());
        });

        for (final corner in CallPreviewCorner.values) {
          test('a preview in the ${corner.name} corner', () async {
            final store = await open();
            final layout = CallPreviewLayout(corner: corner, share: 0.25);
            await store.write(layout);
            expect(store.read(), layout);
          });
        }
      });
    });
  }

  group('CallPreviewLayoutNotifier', () {
    test('build: the stored layout', () {
      final (_, container, _) = _setup(MemoryCallPreviewLayoutStore(_topLeft));
      expect(container.read(callPreviewLayoutProvider), _topLeft);
    });

    test('preview: shown and not saved', () {
      final store = MemoryCallPreviewLayoutStore();
      final (notifier, container, _) = _setup(store);
      notifier.preview(_topLeft);
      expect(container.read(callPreviewLayoutProvider), _topLeft);
      expect(store.saved, isNull);
    });

    test('save: the previewed layout', () async {
      final store = MemoryCallPreviewLayoutStore();
      final (notifier, _, _) = _setup(store);
      notifier.preview(_topLeft);
      await notifier.save();
      expect(store.saved, _topLeft);
    });

    test('set: shown and saved', () async {
      final store = MemoryCallPreviewLayoutStore();
      final (notifier, container, _) = _setup(store);
      await notifier.set(_topLeft);
      expect(container.read(callPreviewLayoutProvider), _topLeft);
      expect(store.saved, _topLeft);
    });

    test('set: a refused save keeps the layout shown and logs why', () async {
      final store = MemoryCallPreviewLayoutStore()
        ..writeError = const FileSystemException('disk full');
      final (notifier, container, logs) = _setup(store);
      await notifier.set(_topLeft);
      expect(container.read(callPreviewLayoutProvider), _topLeft);
      expect(store.saved, isNull);
      expect(logs, [
        'mosh: call preview layout not saved: '
            '${const FileSystemException('disk full')}'
      ]);
    });
  });
}
