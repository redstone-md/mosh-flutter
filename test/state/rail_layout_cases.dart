import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/state/rail_layout_provider.dart';

import '../support/rail_layout.dart';

const _chosen = RailLayout(width: 312, collapsed: true);

/// Each store the round trips run against, built fresh per test.
final _stores = <String, Future<RailLayoutStore> Function()>{
  'RailLayoutStore': () async {
    final dir = await Directory.systemTemp.createTemp('mosh-rail-layout-');
    addTearDown(() => dir.delete(recursive: true));
    return RailLayoutStore(dir);
  },
  'MemoryRailLayoutStore': () async => MemoryRailLayoutStore(),
};

/// The notifier over [store], with what it logs collected in the returned
/// list.
(RailLayoutNotifier, ProviderContainer, List<String>) _setup(
    MemoryRailLayoutStore store) {
  final container = ProviderContainer(
      overrides: [railLayoutStoreProvider.overrideWithValue(store)]);
  addTearDown(container.dispose);
  final logs = <String>[];
  final print = debugPrint;
  debugPrint = (message, {wrapWidth}) => logs.add(message ?? '');
  addTearDown(() => debugPrint = print);
  return (container.read(railLayoutProvider.notifier), container, logs);
}

void main() {
  group('RailLayout', () {
    group('fromJson', () {
      test('every field set', () {
        expect(
            RailLayout.fromJson({'width': 312.0, 'collapsed': true}), _chosen);
      });

      test('no fields', () {
        expect(RailLayout.fromJson({}), const RailLayout());
      });

      test('a whole-number width', () {
        expect(
            RailLayout.fromJson({'width': 312}), const RailLayout(width: 312));
      });

      test('a width that is not a number', () {
        expect(RailLayout.fromJson({'width': 'wide'}), const RailLayout());
      });

      test('an infinite width', () {
        expect(RailLayout.fromJson({'width': double.infinity}),
            const RailLayout());
      });

      test('a collapsed flag that is not a bool', () {
        expect(RailLayout.fromJson({'collapsed': 'yes'}), const RailLayout());
      });
    });

    group('toJson', () {
      test('every field set', () {
        expect(_chosen.toJson(), {'width': 312.0, 'collapsed': true});
      });

      test('the default layout', () {
        expect(
            const RailLayout().toJson(), {'width': null, 'collapsed': false});
      });
    });
  });

  for (final MapEntry(key: name, value: open) in _stores.entries) {
    group(name, () {
      group('layout round trip', () {
        test('nothing written', () async {
          final store = await open();
          expect(store.read(), const RailLayout());
        });

        test('a chosen width, collapsed', () async {
          final store = await open();
          await store.write(_chosen);
          expect(store.read(), _chosen);
        });

        test('the default layout', () async {
          final store = await open();
          await store.write(const RailLayout());
          expect(store.read(), const RailLayout());
        });
      });
    });
  }

  group('RailLayoutStore', () {
    test('read: no data directory yet', () {
      expect(RailLayoutStore(null).read(), const RailLayout());
    });
  });

  group('RailLayoutNotifier', () {
    test('build: the stored layout', () {
      final (_, container, _) = _setup(MemoryRailLayoutStore(_chosen));
      expect(container.read(railLayoutProvider), _chosen);
    });

    test('preview: shown and not saved', () {
      final store = MemoryRailLayoutStore();
      final (notifier, container, _) = _setup(store);
      notifier.preview(_chosen);
      expect(container.read(railLayoutProvider), _chosen);
      expect(store.saved, isNull);
    });

    test('save: the previewed layout', () async {
      final store = MemoryRailLayoutStore();
      final (notifier, _, _) = _setup(store);
      notifier.preview(_chosen);
      await notifier.save();
      expect(store.saved, _chosen);
    });

    test('set: shown and saved', () async {
      final store = MemoryRailLayoutStore();
      final (notifier, container, _) = _setup(store);
      await notifier.set(_chosen);
      expect(container.read(railLayoutProvider), _chosen);
      expect(store.saved, _chosen);
    });

    test('set: a refused save keeps the layout shown and logs why', () async {
      final store = MemoryRailLayoutStore()
        ..writeError = const FileSystemException('disk full');
      final (notifier, container, logs) = _setup(store);
      await notifier.set(_chosen);
      expect(container.read(railLayoutProvider), _chosen);
      expect(store.saved, isNull);
      expect(logs, [
        'mosh: chat list layout not saved: '
            '${const FileSystemException('disk full')}'
      ]);
    });

    test('toggle: an open list collapses, keeping its width', () async {
      final store = MemoryRailLayoutStore(const RailLayout(width: 312));
      final (notifier, container, _) = _setup(store);
      await notifier.toggle();
      expect(container.read(railLayoutProvider), _chosen);
      expect(store.saved, _chosen);
    });

    test('toggle: a collapsed list opens', () async {
      final store = MemoryRailLayoutStore(_chosen);
      final (notifier, container, _) = _setup(store);
      await notifier.toggle();
      expect(container.read(railLayoutProvider), const RailLayout(width: 312));
      expect(store.saved, const RailLayout(width: 312));
    });
  });
}
