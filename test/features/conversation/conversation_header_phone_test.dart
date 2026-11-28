// The Top bar on a phone: the line under the name is read in full. Measured
// with the app's real font, because the test font is far wider.
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/channel_screen.dart';
import 'package:mosh/src/features/conversation/conversation_call_binding.dart'
    show conversationCallBindingProvider;
import 'package:mosh/src/features/conversation/dm_screen.dart';
import 'package:mosh/src/features/conversation/group_screen.dart';
import 'package:mosh/src/features/voice_call/voice_call_binding.dart';
import 'package:mosh/src/rust/private_group_runtime.dart' show GroupNameStatus;
import 'package:mosh/src/rust/private_dm_runtime/transport.dart'
    show PeerTransport;
import 'package:mosh/src/state/channel_group_providers.dart';
import 'package:mosh/src/state/session_providers.dart';

import '../../support/message_builders.dart';
import '../../support/pump.dart';

const _phone = Size(390, 844);

/// Per kind: the screen, what it reads, and its longest ordinary line.
final _cases = <String, (Widget, List<Override>, Map<String, String>)>{
  'private chat over a relay': (
    const DmScreen(sessionId: 'dm'),
    [
      conversationCallBindingProvider.overrideWithValue(voiceCallBinding),
      activeSessionProvider('dm').overrideWith((ref) async => TestSnapshots.dm(
          sessionId: 'dm',
          peerDisplayName: 'Maya Chen',
          transport: PeerTransport.relayed)),
    ],
    {
      'en': 'Connected, relayed by the network',
      'ru': 'Подключено, через ретранслятор сети',
    },
  ),
  'group of 128 seen by its admin': (
    const GroupScreen(groupId: 'group'),
    [
      groupSnapshotProvider('group').overrideWith((ref) async =>
          TestSnapshots.group(
              groupId: 'group',
              deviceFingerprint: 'fp-me',
              messages: [],
              label: 'Weekend plans',
              memberCount: BigInt.from(128))),
    ],
    {
      'en': 'Admin, 128 members, MLS ready',
      'ru': 'Администратор, 128 участников, MLS готов',
    },
  ),
  'group whose rename has not been sent': (
    const GroupScreen(groupId: 'group'),
    [
      groupSnapshotProvider('group').overrideWith((ref) async =>
          TestSnapshots.group(
              groupId: 'group',
              deviceFingerprint: 'fp-me',
              messages: [],
              label: 'Weekend plans',
              nameStatus: const GroupNameStatus(pending: true),
              memberCount: BigInt.from(128))),
    ],
    {
      'en': 'Admin, 128 members, MLS ready, name change not sent yet',
      'ru': 'Администратор, 128 участников, MLS готов, '
          'название ещё не отправлено',
    },
  ),
  'channel': (
    const ChannelScreen(name: 'photography'),
    [
      channelSnapshotProvider('photography').overrideWith((ref) async =>
          TestSnapshots.channel(
              name: 'photography', deviceFingerprint: 'fp-me', messages: [])),
    ],
    {
      'en': 'Public channel, not encrypted',
      'ru': 'Публичный канал, без шифрования',
    },
  ),
};

void main() {
  setUpAll(() async {
    final font = await File('assets/fonts/Onest-Regular.ttf').readAsBytes();
    await (FontLoader('Onest')
          ..addFont(Future.value(ByteData.sublistView(font))))
        .load();
  });

  for (final MapEntry(key: kind, value: (screen, overrides, lines))
      in _cases.entries) {
    for (final MapEntry(key: locale, value: line) in lines.entries) {
      testWidgets('$kind, $locale: the phone shows the whole status line',
          (tester) async {
        tester.view
          ..physicalSize = _phone
          ..devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        await pumpScreen(
            tester,
            Builder(
                builder: (context) => Localizations.override(
                    context: context, locale: Locale(locale), child: screen)),
            overrides: overrides);
        final status = tester.renderObject<RenderParagraph>(find.text(line));
        expect(status.didExceedMaxLines, isFalse);
      });
    }
  }

  testWidgets('the phone keeps the call in the bar; video is in the menu',
      (tester) async {
    tester.view
      ..physicalSize = _phone
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final (screen, overrides, _) = _cases['private chat over a relay']!;
    await pumpScreen(tester, screen, overrides: overrides);
    expect(find.byTooltip('Start voice call'), findsOneWidget);
    await tester.tap(find.byTooltip('More chat actions'));
    await tester.pumpAndSettle();
    expect(find.text('Start video call'), findsOneWidget);
  });
}
