import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/conversation_banners.dart';
import 'package:mosh/src/features/conversation/conversation_snapshot.dart';
import 'package:mosh/src/features/shared/mosh_notice.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';
import 'package:mosh/src/rust/conversation/recovery.dart';

import '../../support/message_builders.dart';
import '../../support/pump.dart';

// What each history state says is in history_notice_cases.dart; these
// check that each kind hands its own state to the notice.
void main() {
  testWidgets('a channel importing its history says so', (tester) async {
    await pumpScreen(
        tester,
        ConversationBanners(
          target: const ChannelTarget('history'),
          snapshot: ChannelConversation(
              const ChannelTarget('history'),
              TestSnapshots.channel(
                name: 'history',
                deviceFingerprint: 'reader',
                messages: const [],
                historySync:
                    const HistorySync(state: HistorySyncState.importing),
              )),
        ));

    expect(find.text('Importing message history'), findsOneWidget);
  });

  testWidgets('a DM waiting for a device to restore its history says so',
      (tester) async {
    await pumpScreen(
        tester,
        ConversationBanners(
          target: const DmTarget('history'),
          snapshot: DmConversation(
              const DmTarget('history'),
              TestSnapshots.dm(
                  sessionId: 'history',
                  historySync: DmHistorySyncState.waitingForSource)),
        ));

    expect(find.text('Waiting for message history'), findsOneWidget);
    expect(
        find.text(
            'Waiting for a participant to come online to restore messages.'),
        findsOneWidget);
  });

  testWidgets('a DM whose history is complete shows no notice', (tester) async {
    await pumpScreen(
        tester,
        ConversationBanners(
          target: const DmTarget('history'),
          snapshot: DmConversation(
              const DmTarget('history'),
              TestSnapshots.dm(
                  sessionId: 'history',
                  historySync: DmHistorySyncState.complete)),
        ));

    expect(find.byType(MoshNotice), findsNothing);
  });
}
