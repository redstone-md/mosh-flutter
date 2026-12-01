import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/platform/app_data_dir.dart';
import 'package:mosh/src/platform/preference_file.dart';

final localePreferenceStoreProvider = Provider<LocalePreferenceStore>((ref) {
  final path = appDataDir();
  return LocalePreferenceStore(path == null ? null : Directory(path));
});

/// UI preference only. Missing or invalid data means System.
class LocalePreferenceStore {
  LocalePreferenceStore(Directory? directory)
      : _file = PreferenceFile(directory, 'interface-language');
  final PreferenceFile _file;

  Locale? read() => localeFromPreference(_file.read());

  Future<void> write(Locale? locale) =>
      _file.write(localePreferenceText(locale));
}

/// The language the stored [text] names; null, which is System, for
/// anything else.
Locale? localeFromPreference(String? text) => switch (text?.trim()) {
      'en' => const Locale('en'),
      'ru' => const Locale('ru'),
      _ => null,
    };

/// The text [locale] is stored as, `system` for null. A language the app
/// has no translation for is refused.
String localePreferenceText(Locale? locale) => switch (locale?.languageCode) {
      null => 'system',
      'en' => 'en',
      'ru' => 'ru',
      _ => throw ArgumentError.value(locale, 'locale', 'Unsupported language'),
    };
