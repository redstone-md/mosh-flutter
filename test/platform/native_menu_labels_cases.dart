import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/platform/native_menu_labels.dart';

/// The identifiers of the items in the macOS main menu.
Set<String> _xibMenuIds() {
  final xib = File('macos/Runner/Base.lproj/MainMenu.xib').readAsStringSync();
  return RegExp(r'<menuItem identifier="([^"]+)"')
      .allMatches(xib)
      .map((m) => m[1]!)
      .toSet();
}

void main() {
  group('nativeMenuLabels', () {
    test('Russian, for every item of the macOS menu', () {
      final ids = _xibMenuIds();
      final labels =
          nativeMenuLabels(lookupAppLocalizations(const Locale('ru')));
      expect(ids.length, 51);
      expect(labels.keys.toSet(), {...ids, 'nativeMenuExitFullScreen'});
      expect(labels.values.where((label) => label.isEmpty), isEmpty);
      expect(labels['nativeMenuCopy'], 'Скопировать');
      expect(labels['nativeMenuQuitMosh'], 'Завершить Mosh');
    });
  });
}
