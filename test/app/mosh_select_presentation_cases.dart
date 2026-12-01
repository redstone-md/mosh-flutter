import 'package:flutter/foundation.dart' show TargetPlatform;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/app/mosh_select_presentation.dart';

void main() {
  group('selectOpensSheet', () {
    test('a wide Windows window', () {
      expect(selectOpensSheet(1200, TargetPlatform.windows), isFalse);
    });

    test('a Windows window exactly 600 px wide', () {
      expect(selectOpensSheet(600, TargetPlatform.windows), isFalse);
    });

    test('a Windows window 599 px wide', () {
      expect(selectOpensSheet(599, TargetPlatform.windows), isTrue);
    });

    test('an Android tablet 1200 px wide', () {
      expect(selectOpensSheet(1200, TargetPlatform.android), isTrue);
    });

    test('an iPad 1200 px wide', () {
      expect(selectOpensSheet(1200, TargetPlatform.iOS), isTrue);
    });
  });

  group('selectWellText', () {
    test('a chosen option', () {
      expect(
          selectWellText(
              chosen: 'USB microphone', label: 'Microphone', showLabel: true),
          'USB microphone');
    });

    test('nothing chosen, with the label drawn above', () {
      expect(selectWellText(chosen: null, label: 'Microphone', showLabel: true),
          '');
    });

    test('nothing chosen, with no label above', () {
      expect(
          selectWellText(chosen: null, label: 'Microphone', showLabel: false),
          'Microphone');
    });
  });
}
