// What the notice above a DM or a channel says while its history arrives.
// Where each kind shows it is in dm_history_banner_cases.dart.
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/history_notice.dart';
import 'package:mosh/src/rust/conversation/recovery.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart'
    show DmHistorySyncState;

final _l = lookupAppLocalizations(const Locale('en'));

void main() {
  group('dmHistoryState', () {
    test('waiting for a source', () {
      expect(dmHistoryState(DmHistorySyncState.waitingForSource),
          HistorySyncState.waitingForSource);
    });

    test('importing', () {
      expect(dmHistoryState(DmHistorySyncState.importing),
          HistorySyncState.importing);
    });

    test('complete', () {
      expect(dmHistoryState(DmHistorySyncState.complete),
          HistorySyncState.complete);
    });

    test('no state reported', () {
      expect(dmHistoryState(null), isNull);
    });
  });

  group('historyNoticeCopy', () {
    test('waiting for a source', () {
      expect(historyNoticeCopy(_l, HistorySyncState.waitingForSource), (
        'Waiting for message history',
        'Waiting for a participant to come online to restore messages.'
      ));
    });

    test('importing', () {
      expect(historyNoticeCopy(_l, HistorySyncState.importing), (
        'Importing message history',
        'You can keep messaging while older messages load.'
      ));
    });

    test('complete', () {
      expect(historyNoticeCopy(_l, HistorySyncState.complete), isNull);
    });

    test('no state reported', () {
      expect(historyNoticeCopy(_l, null), isNull);
    });
  });
}
