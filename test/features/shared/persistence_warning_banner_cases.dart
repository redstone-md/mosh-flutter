// Widget test for `PersistenceWarningBanner`: a screen reader hears its
// title and body once, as one region. The wording of each warning is
// `persistence_warning_copy_cases.dart`.
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/shared/persistence_warning_banner.dart';
import 'package:mosh/src/state/persistence_warning_provider.dart';
import '../../support/pump.dart';

void main() {
  testWidgets('announces title and body once, without the icon',
      (tester) async {
    final warning = PersistenceWarning(
      kind: PersistenceWarningKind.unavailable,
      reason: 'no instance',
    );
    await pumpScreen(
        tester, Scaffold(body: PersistenceWarningBanner(warning: warning)));

    final l = AppLocalizations.of(
        tester.element(find.byType(PersistenceWarningBanner)))!;
    final title = l.persistenceWarningUnavailableTitle;
    final body = l.persistenceWarningUnavailableBody(' Reason: no instance');
    expect(
      tester.getSemantics(find.byType(PersistenceWarningBanner)),
      isSemantics(label: '$title. $body'),
    );
  });
}
