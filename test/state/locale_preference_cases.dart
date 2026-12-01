import 'dart:async';
import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/state/locale_preference_store.dart';
import 'package:mosh/src/state/locale_provider.dart';

import '../support/locale.dart';

/// Each store the round trips run against, built fresh per test.
final _stores = <String, Future<LocalePreferenceStore> Function()>{
  'LocalePreferenceStore': () async {
    final dir = await Directory.systemTemp.createTemp('mosh-language-test-');
    addTearDown(() => dir.delete(recursive: true));
    return LocalePreferenceStore(dir);
  },
  'MemoryLocalePreferenceStore': () async => MemoryLocalePreferenceStore(),
};

ProviderContainer _containerFor(LocalePreferenceStore store) {
  final container = ProviderContainer(overrides: [
    localePreferenceStoreProvider.overrideWithValue(store),
  ]);
  addTearDown(container.dispose);
  return container;
}

void main() {
  group('localeFromPreference', () {
    test('nothing stored', () {
      expect(localeFromPreference(null), isNull);
    });

    test('English', () {
      expect(localeFromPreference('en'), const Locale('en'));
    });

    test('Russian with a trailing newline', () {
      expect(localeFromPreference('ru\n'), const Locale('ru'));
    });

    test('System', () {
      expect(localeFromPreference('system'), isNull);
    });

    test('a language the app lacks', () {
      expect(localeFromPreference('unsupported'), isNull);
    });
  });

  group('localePreferenceText', () {
    test('System', () {
      expect(localePreferenceText(null), 'system');
    });

    test('English', () {
      expect(localePreferenceText(const Locale('en')), 'en');
    });

    test('Russian', () {
      expect(localePreferenceText(const Locale('ru')), 'ru');
    });

    test('a language the app lacks', () {
      expect(
          () => localePreferenceText(const Locale('fr')), throwsArgumentError);
    });
  });

  for (final MapEntry(key: name, value: open) in _stores.entries) {
    group(name, () {
      group('language round trip', () {
        test('nothing written', () async {
          final store = await open();
          expect(store.read(), isNull);
        });

        test('English', () async {
          final store = await open();
          await store.write(const Locale('en'));
          expect(store.read(), const Locale('en'));
        });

        test('Russian', () async {
          final store = await open();
          await store.write(const Locale('ru'));
          expect(store.read(), const Locale('ru'));
        });

        test('System after a language', () async {
          final store = await open();
          await store.write(const Locale('ru'));
          await store.write(null);
          expect(store.read(), isNull);
        });
      });
    });
  }

  group('LocalePreferenceStore', () {
    test('read: no data directory yet', () {
      expect(LocalePreferenceStore(null).read(), isNull);
    });
  });

  group('LocaleNotifier', () {
    test('build: the stored language', () {
      final container =
          _containerFor(MemoryLocalePreferenceStore(const Locale('ru')));
      expect(container.read(localeProvider), const Locale('ru'));
    });

    test('setLocale: shown only once saved', () async {
      final pending = Completer<void>();
      final store = MemoryLocalePreferenceStore(const Locale('en'))
        ..pendingWrite = pending.future;
      final container = _containerFor(store);
      final saving =
          container.read(localeProvider.notifier).setLocale(const Locale('ru'));
      expect(container.read(localeProvider), const Locale('en'));
      pending.complete();
      await saving;
      expect(container.read(localeProvider), const Locale('ru'));
      expect(store.locale, const Locale('ru'));
    });

    test('setLocale: a refused save keeps the language shown', () async {
      final store = MemoryLocalePreferenceStore(const Locale('ru'))
        ..writeError = Exception('disk refused');
      final container = _containerFor(store);
      await expectLater(container.read(localeProvider.notifier).setLocale(null),
          throwsException);
      expect(container.read(localeProvider), const Locale('ru'));
    });

    test('setLocale: disposed during the save, the save still lands', () async {
      final pending = Completer<void>();
      final store = MemoryLocalePreferenceStore()
        ..pendingWrite = pending.future;
      final container = ProviderContainer(overrides: [
        localePreferenceStoreProvider.overrideWithValue(store),
      ]);
      final saving =
          container.read(localeProvider.notifier).setLocale(const Locale('ru'));
      container.dispose();
      pending.complete();
      await saving;
      expect(store.locale, const Locale('ru'));
    });
  });
}
