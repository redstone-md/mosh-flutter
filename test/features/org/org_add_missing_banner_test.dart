// While members are being added the button is Loading: it keeps its label,
// so the row does not lose its meaning, and a second press adds nothing.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/app/mosh_theme.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/org/org_add_missing_banner.dart';

void main() {
  Future<int Function()> pumpBanner(WidgetTester tester,
      {required bool busy}) async {
    var added = 0;
    await tester.pumpWidget(MaterialApp(
      theme: moshThemeData,
      home: Scaffold(
        body: OrgAddMissingBanner(
          title: '2 members from the list are not in this group',
          busy: busy,
          onAdd: () => added++,
          addLabel: 'Add to group',
        ),
      ),
    ));
    return () => added;
  }

  testWidgets('a loading Add button keeps its label and ignores the press',
      (tester) async {
    final added = await pumpBanner(tester, busy: true);

    expect(find.text('Add to group'), findsOneWidget);
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
    await tester.tap(find.text('Add to group'), warnIfMissed: false);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect(added(), 0);
  });

  test('the Russian title declines the number of missing members', () {
    final ru = lookupAppLocalizations(const Locale('ru'));
    expect(ru.orgMissing(1), '1 участник из списка не в этой группе');
    expect(ru.orgMissing(2), '2 участника из списка не в этой группе');
    expect(ru.orgMissing(5), '5 участников из списка не в этой группе');
    expect(ru.orgMissing(21), '21 участник из списка не в этой группе');
  });

  testWidgets('an idle Add button adds the missing members', (tester) async {
    final added = await pumpBanner(tester, busy: false);

    expect(find.byType(CircularProgressIndicator), findsNothing);
    await tester.tap(find.text('Add to group'));
    expect(added(), 1);
  });
}
