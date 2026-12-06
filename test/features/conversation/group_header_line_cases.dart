// The line under a group's name in the Top bar, and the rename note that
// stands alone where the line does not fit.
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/group_header_line.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport/tor/status.dart';
import 'package:mosh/src/rust/private_group_runtime.dart'
    show GroupNameStatus, GroupSnapshot;

import '../../support/message_builders.dart';

const _pending = GroupNameStatus(pending: true);
const _rejected = GroupNameStatus(pending: false, error: 'permission_changed');

GroupSnapshot _group({
  bool admin = false,
  int members = 2,
  String state = 'ready',
  GroupNameStatus? nameStatus,
  bool anonymous = false,
}) =>
    TestSnapshots.group(
        groupId: 'g',
        deviceFingerprint: 'fp-me',
        messages: const [],
        isAdmin: admin,
        memberCount: BigInt.from(members),
        state: state,
        nameStatus: nameStatus,
        anonymous: anonymous);

void main() {
  final en = lookupAppLocalizations(const Locale('en'));
  final ru = lookupAppLocalizations(const Locale('ru'));

  group('groupHeaderLine', () {
    test('a member of two', () {
      expect(groupHeaderLine(en, _group()),
          '2 members, MLS ready, direct, members see your IP');
    });

    test('an admin', () {
      expect(groupHeaderLine(en, _group(admin: true)),
          'Admin, 2 members, MLS ready, direct, members see your IP');
    });

    test('a group of one', () {
      expect(groupHeaderLine(en, _group(members: 1)),
          '1 member, MLS ready, direct, members see your IP');
    });

    test('an MLS state with no wording of its own', () {
      expect(groupHeaderLine(en, _group(state: 'Active')),
          '2 members, MLS Active, direct, members see your IP');
    });

    test('a rename not sent yet', () {
      expect(groupHeaderLine(en, _group(admin: true, nameStatus: _pending)),
          'Admin, 2 members, MLS ready, direct, members see your IP, name change not sent yet');
    });

    test('a rejected rename', () {
      expect(groupHeaderLine(en, _group(admin: true, nameStatus: _rejected)),
          'Admin, 2 members, MLS ready, direct, members see your IP, name change rejected');
    });

    test('a rename that has landed', () {
      expect(
          groupHeaderLine(
              en, _group(nameStatus: const GroupNameStatus(pending: false))),
          '2 members, MLS ready, direct, members see your IP');
    });

    test('a rejection still marked pending', () {
      const status =
          GroupNameStatus(pending: true, error: 'permission_changed');
      expect(groupHeaderLine(en, _group(nameStatus: status)),
          '2 members, MLS ready, direct, members see your IP, name change rejected');
    });

    test('a group off Moss', () {
      expect(groupHeaderLine(en, _group(anonymous: true)),
          '2 members, MLS ready, through Tor (beta)');
    });

    test('an admin of 128 in Russian', () {
      expect(groupHeaderLine(ru, _group(admin: true, members: 128)),
          'Администратор, 128 участников, MLS готов, напрямую, участники видят IP');
    });
  });

  group('groupHeaderUrgentLine', () {
    test('no rename on Moss: who sees the IP', () {
      expect(
          groupHeaderUrgentLine(en, _group()), 'Direct, members see your IP');
    });

    test('no rename off Moss', () {
      expect(groupHeaderUrgentLine(en, _group(anonymous: true)), isNull);
    });

    test('off Moss while Tor starts, in Russian', () {
      const starting = TorStatus(phase: TorPhase.starting);
      expect(groupHeaderLine(ru, _group(anonymous: true), tor: starting),
          '2 участника, MLS готов, Tor запускается');
      expect(groupHeaderUrgentLine(ru, _group(anonymous: true), tor: starting),
          'Tor запускается');
    });

    test('a rename not sent yet', () {
      expect(groupHeaderUrgentLine(en, _group(nameStatus: _pending)),
          'Name change not sent yet');
    });

    test('a rejected rename in Russian', () {
      expect(groupHeaderUrgentLine(ru, _group(nameStatus: _rejected)),
          'Название не изменено');
    });
  });
}
