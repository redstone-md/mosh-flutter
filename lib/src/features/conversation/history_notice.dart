import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/rust/conversation/recovery.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart'
    show DmHistorySyncState;

/// A DM's history state as the notice a DM and a channel share reads it.
HistorySyncState? dmHistoryState(DmHistorySyncState? state) => switch (state) {
      DmHistorySyncState.waitingForSource => HistorySyncState.waitingForSource,
      DmHistorySyncState.importing => HistorySyncState.importing,
      DmHistorySyncState.complete => HistorySyncState.complete,
      null => null,
    };

/// What the notice above a conversation says while its history is on its
/// way: waiting for a device to restore it from, or importing it. Null once
/// the history is complete, or when the runtime reports no state.
(String title, String body)? historyNoticeCopy(
        AppLocalizations l, HistorySyncState? state) =>
    switch (state) {
      HistorySyncState.waitingForSource => (
          l.dmHistoryWaitingTitle,
          l.dmHistoryWaitingBody
        ),
      HistorySyncState.importing => (
          l.dmHistoryImportingTitle,
          l.dmHistoryImportingBody
        ),
      HistorySyncState.complete || null => null,
    };
