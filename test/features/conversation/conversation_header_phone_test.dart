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

/// Widths of the phones in use: the narrowest the app lays out, the small
/// Android one and the common one.
const _phones = [320.0, 360.0, 390.0];

List<Override> _group([GroupNameStatus? nameStatus, int members = 128]) => [
      groupSnapshotProvider('group').overrideWith((ref) async =>
          TestSnapshots.group(
              groupId: 'group',
              deviceFingerprint: 'fp-me',
              messages: [],
              label: 'Weekend plans',
              nameStatus: nameStatus,
              memberCount: BigInt.from(members))),
    ];

/// Per kind: the screen, what it reads, and what the phone must show whole:
/// the kind's longest line, or the part of it that stands alone where the
/// line does not fit: an unsettled rename's note, a channel's exposed IP.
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
      'en': 'Connected, relayed',
      'ru': 'Подключено, через реле',
    },
  ),
  'group of 128 seen by its admin': (
    const GroupScreen(groupId: 'group'),
    _group(),
    {
      'en': 'direct, members see your IP',
      'ru': 'напрямую, участники видят IP',
    },
  ),
  'group whose rename has not been sent': (
    const GroupScreen(groupId: 'group'),
    _group(const GroupNameStatus(pending: true)),
    {
      'en': 'name change not sent yet',
      'ru': 'название ещё не отправлено',
    },
  ),
  'group whose rename was rejected': (
    const GroupScreen(groupId: 'group'),
    _group(const GroupNameStatus(pending: false, error: 'permission_changed')),
    {
      'en': 'name change rejected',
      'ru': 'название не изменено',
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
      'en': 'direct, members see your IP',
      'ru': 'напрямую, участники видят IP',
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
      for (final width in _phones) {
        testWidgets(
            '$kind, $locale, $width: the phone shows the whole status line',
            (tester) async {
          tester.view
            ..physicalSize = Size(width, 844)
            ..devicePixelRatio = 1;
          addTearDown(tester.view.reset);
          await pumpScreen(
              tester,
              Builder(
                  builder: (context) => Localizations.override(
                      context: context, locale: Locale(locale), child: screen)),
              overrides: overrides);
          final status = tester.renderObject<RenderParagraph>(
              find.textContaining(
                  RegExp(RegExp.escape(line), caseSensitive: false)));
          expect(status.didExceedMaxLines, isFalse);
        });
      }
    }
  }

  for (final MapEntry(key: locale, value: line) in {
    'en': 'direct, members see your IP',
    'ru': 'напрямую, участники видят IP',
  }.entries) {
    testWidgets('$locale, 320: a channel too wide for the phone keeps its IP',
        (tester) async {
      tester.view
        ..physicalSize = const Size(320, 844)
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final (screen, overrides, _) = _cases['channel']!;
      await pumpScreen(
          tester,
          Builder(
              builder: (context) => Localizations.override(
                  context: context, locale: Locale(locale), child: screen)),
          overrides: overrides);
      expect(find.text(line), findsOneWidget);
    });
  }

  for (final MapEntry(key: locale, value: line) in {
    'en': 'Admin, 2 members, MLS ready, direct, members see your IP, '
        'name change not sent yet',
    'ru': 'Администратор, 2 участника, MLS готов, '
        'напрямую, участники видят IP, название ещё не отправлено',
  }.entries) {
    testWidgets('$locale, 600: a rename note stays in the line it fits',
        (tester) async {
      tester.view
        ..physicalSize = const Size(600, 932)
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await pumpScreen(
          tester,
          Builder(
              builder: (context) => Localizations.override(
                  context: context,
                  locale: Locale(locale),
                  child: const GroupScreen(groupId: 'group'))),
          overrides: _group(const GroupNameStatus(pending: true), 2));
      expect(find.text(line), findsOneWidget);
    });
  }

  testWidgets('enlarged text keeps the status inside the bar', (tester) async {
    tester.view
      ..physicalSize = _phone
      ..devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 1.3;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    final (screen, overrides, _) =
        _cases['group whose rename has not been sent']!;
    await pumpScreen(tester, screen, overrides: overrides);
    final title = find.byKey(const ValueKey('conversation-header-details'));
    expect(tester.getSize(title).height, lessThanOrEqualTo(64));
  });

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
