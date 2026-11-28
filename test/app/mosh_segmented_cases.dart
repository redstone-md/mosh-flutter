// The Segmented control: one of its segments is the chosen one, a press on
// another reports that segment's value, and a screen reader hears what the
// choice is, each segment's name and which one is selected.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/app/mosh_segmented.dart';

import '../support/pump.dart';

enum _Fruit { apple, pear }

Future<List<_Fruit>> _pump(WidgetTester tester,
    {_Fruit selected = _Fruit.apple, bool enabled = true}) async {
  final picked = <_Fruit>[];
  await pumpScreen(
      tester,
      Scaffold(
          body: Center(
              child: MoshSegmented<_Fruit>(
                  semanticLabel: 'Fruit',
                  segments: const [
                    MoshSegment(_Fruit.apple, 'Apple'),
                    MoshSegment(_Fruit.pear, 'Pear'),
                  ],
                  selected: selected,
                  onChanged: enabled ? picked.add : null))));
  return picked;
}

void main() {
  testWidgets('a press on another segment reports its value', (tester) async {
    final picked = await _pump(tester);
    await tester.tap(find.text('Pear'));
    expect(picked, [_Fruit.pear]);
  });

  testWidgets('the selected segment has nothing to report', (tester) async {
    final picked = await _pump(tester);
    await tester.tap(find.text('Apple'));
    expect(picked, isEmpty);
  });

  testWidgets('a disabled control takes no press and no key', (tester) async {
    final picked = await _pump(tester, enabled: false);
    await tester.tap(find.text('Pear'));
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(picked, isEmpty);
  });

  testWidgets('the keyboard reaches a segment and chooses it', (tester) async {
    final picked = await _pump(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(picked, [_Fruit.pear]);
  });

  testWidgets('a screen reader hears the choice and which segment is selected',
      (tester) async {
    final semantics = tester.ensureSemantics();
    await _pump(tester, selected: _Fruit.pear);
    expect(
        tester.getSemantics(find.text('Pear')),
        isSemantics(
            label: 'Pear',
            isButton: true,
            isEnabled: true,
            hasSelectedState: true,
            isSelected: true,
            isInMutuallyExclusiveGroup: true,
            hasTapAction: true));
    expect(tester.getSemantics(find.text('Apple')),
        isSemantics(label: 'Apple', hasSelectedState: true, isSelected: false));
    expect(find.bySemanticsLabel('Fruit'), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('a disabled control still says which segment is selected',
      (tester) async {
    final semantics = tester.ensureSemantics();
    await _pump(tester, selected: _Fruit.pear, enabled: false);
    expect(tester.getSemantics(find.text('Pear')),
        isSemantics(label: 'Pear', isEnabled: false, isSelected: true));
    semantics.dispose();
  });
}
