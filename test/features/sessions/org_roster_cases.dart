import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/features/sessions/org_roster.dart';
import 'package:mosh/src/rust/org_runtime.dart'
    show OrgDmLink, OrgMemberView, OrgSnapshot;

const _self = OrgMemberView(
    accountId: 'peer-self', name: 'Me', role: 'admin', isSelf: true);
const _ann = OrgMemberView(
    accountId: 'peer-1', name: 'Ann', role: 'member', isSelf: false);
const _bob = OrgMemberView(
    accountId: 'peer-2', name: 'Bob', role: 'member', isSelf: false);

OrgSnapshot _org({
  List<OrgMemberView> members = const [_self, _ann],
  List<OrgDmLink> dmLinks = const [],
}) =>
    OrgSnapshot(
      orgPubkey: 'org-1',
      orgName: 'Night shift',
      meshId: '',
      ownAccountId: 'peer-self',
      confirmationCode: '',
      inRoster: true,
      members: members,
      dmOffers: const [],
      groupOffers: const [],
      dmLinks: dmLinks,
    );

void main() {
  group('linkedSessionId', () {
    test('no links', () {
      expect(linkedSessionId(_org(), _ann), isNull);
    });

    test('a link with a session', () {
      final org = _org(dmLinks: const [
        OrgDmLink(accountId: 'peer-1', sessionId: 'dm-9'),
      ]);
      expect(linkedSessionId(org, _ann), 'dm-9');
    });

    test('a link without a session id', () {
      final org = _org(dmLinks: const [OrgDmLink(accountId: 'peer-1')]);
      expect(linkedSessionId(org, _ann), isNull);
    });

    test('a link with an empty session id', () {
      final org = _org(dmLinks: const [
        OrgDmLink(accountId: 'peer-1', sessionId: ''),
      ]);
      expect(linkedSessionId(org, _ann), isNull);
    });

    test('a link to another member', () {
      final org = _org(dmLinks: const [
        OrgDmLink(accountId: 'peer-2', sessionId: 'dm-7'),
      ]);
      expect(linkedSessionId(org, _ann), isNull);
    });

    test('offers in flight before the session', () {
      final org = _org(dmLinks: const [
        OrgDmLink(accountId: 'peer-1'),
        OrgDmLink(accountId: 'peer-1', sessionId: ''),
        OrgDmLink(accountId: 'peer-1', sessionId: 'dm-9'),
      ]);
      expect(linkedSessionId(org, _ann), 'dm-9');
    });
  });

  group('orgGroupInvitees', () {
    test('a roster of us and two others', () {
      expect(orgGroupInvitees(_org(members: const [_self, _ann, _bob])),
          ['peer-1', 'peer-2']);
    });

    test('a roster of us alone', () {
      expect(orgGroupInvitees(_org(members: const [_self])), isEmpty);
    });
  });

  group('orgGroupLabel', () {
    test('a plain label', () {
      expect(orgGroupLabel('Night shift'), 'Night shift');
    });

    test('a label with spaces around it', () {
      expect(orgGroupLabel('  Night shift  '), 'Night shift');
    });

    test('a blank label', () {
      expect(orgGroupLabel('   '), isNull);
    });

    test('an empty label', () {
      expect(orgGroupLabel(''), isNull);
    });
  });
}
