import 'package:flutter/material.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/shared/mosh_notice.dart';
import 'package:mosh/src/features/shared/persistence_warning_copy.dart';
import 'package:mosh/src/state/persistence_warning_provider.dart';

/// The Storage kind of the Banner card: history is not being saved, and why.
class PersistenceWarningBanner extends StatelessWidget {
  const PersistenceWarningBanner({super.key, required this.warning});

  final PersistenceWarning warning;

  @override
  Widget build(BuildContext context) {
    final (title, body) =
        persistenceWarningCopy(warning, AppLocalizations.of(context)!);
    return MoshNotice(
      tone: MoshNoticeTone.warning,
      icon: MoshIcons.warning,
      title: title,
      detail: body,
    );
  }
}
