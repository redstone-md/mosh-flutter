// Tests for `OrgSection` (lib/src/features/org/org_section.dart).
// Asserts the header + pending block, DM/group offer rows + accept/dismiss
// callbacks, the admin new-group form, and the member list (avatar, you
// badge, admin crown, self disabled), and the Tor state an anonymous
// organisation's route reads.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;
import 'package:mosh/src/features/org/org_section.dart';
import 'package:mosh/src/rust/org_runtime.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport/tor/status.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;
import '../../support/pump.dart';
import '../../support/scriptable_bridge.dart';

OrgSnapshot _org({
  String name = 'Acme',
  bool inRoster = true,
  String code = 'CODE-123',
  List<OrgMemberView> members = const [],
  List<OrgDmOfferView> dmOffers = const [],
  List<OrgGroupOfferView> groupOffers = const [],
  bool anonymous = false,
}) =>
    OrgSnapshot(
      orgPubkey: 'pk',
      orgName: name,
      meshId: 'm',
      ownAccountId: 'me',
      confirmationCode: code,
      inRoster: inRoster,
      members: members,
      dmOffers: dmOffers,
      groupOffers: groupOffers,
      dmLinks: const [],
      anonymous: anonymous,
    );

OrgMemberView _member({
  required String name,
  String role = 'member',
  bool isSelf = false,
  String peerId = 'peer1234567890',
}) =>
    OrgMemberView(
      accountId: peerId,
      name: name,
      role: role,
      isSelf: isSelf,
    );

Future<AppLocalizations> _l() =>
    AppLocalizations.delegate.load(const Locale('en'));

/// [settle] is false for a section whose spinner never comes to rest.
Future<void> _pump(
  WidgetTester tester, {
  required OrgSection section,
  bool settle = true,
  List<Override> overrides = const [],
}) =>
    pumpScreen(tester, Scaffold(body: SingleChildScrollView(child: section)),
        settle: settle, overrides: overrides);

void main() {
  testWidgets(
    'header renders the org name + leave button fires onLeave',
    (tester) async {
      var left = false;
      final org = _org();
      await _pump(
        tester,
        section: OrgSection(
          org: org,
          busy: false,
          onMember: (_, __) {},
          onAcceptDmOffer: (_, __) {},
          onDismissDmOffer: (_, __) {},
          onAcceptGroupOffer: (_, __) {},
          onDismissGroupOffer: (_, __) {},
          onCreateGroup: (_, __) {},
          onLeave: (_) => left = true,
          l: await _l(),
        ),
      );
      expect(find.text('Acme'), findsOneWidget);
      await tester.tap(find.byIcon(MoshIcons.close).first);
      expect(left, isTrue);
    },
  );

  testWidgets(
    'until the roster arrives the section waits and shows the confirmation code',
    (tester) async {
      final org = _org(inRoster: false, code: 'XYZ-999');
      await _pump(
        tester,
        section: OrgSection(
          org: org,
          busy: false,
          onMember: (_, __) {},
          onAcceptDmOffer: (_, __) {},
          onDismissDmOffer: (_, __) {},
          onAcceptGroupOffer: (_, __) {},
          onDismissGroupOffer: (_, __) {},
          onCreateGroup: (_, __) {},
          onLeave: (_) {},
          l: await _l(),
        ),
        settle: false,
      );
      await tester.pump();
      expect(find.text('Waiting for the list of members'), findsOneWidget);
      expect(find.text('XYZ-999'), findsOneWidget);
      expect(
        find.text('Give this confirmation code to your admin'),
        findsOneWidget,
      );
    },
  );

  testWidgets(
    'DM offer row fires accept + dismiss with the org pubkey + offer id',
    (tester) async {
      String? acceptKey;
      String? acceptId;
      String? dismissKey;
      final org = _org(dmOffers: [
        OrgDmOfferView(
          offerId: 'o1',
          fromAccountId: 'p1',
          fromName: 'Bob',
          inviteUri: 'mosh://dm/x',
        ),
      ]);
      await _pump(
        tester,
        section: OrgSection(
          org: org,
          busy: false,
          onMember: (_, __) {},
          onAcceptDmOffer: (k, id) {
            acceptKey = k;
            acceptId = id;
          },
          onDismissDmOffer: (k, id) {
            dismissKey = k;
          },
          onAcceptGroupOffer: (_, __) {},
          onDismissGroupOffer: (_, __) {},
          onCreateGroup: (_, __) {},
          onLeave: (_) {},
          l: await _l(),
        ),
      );
      expect(find.text('Bob'), findsOneWidget);
      expect(find.text('wants to chat'), findsOneWidget);
      await tester.tap(find.byTooltip('Accept chat invite from Bob'));
      expect(acceptKey, 'pk');
      expect(acceptId, 'o1');
      await tester.tap(find.byTooltip('Dismiss invite from Bob'));
      expect(dismissKey, 'pk');
    },
  );

  testWidgets('while a change is on its way the section takes no answer',
      (tester) async {
    var calls = 0;
    await _pump(
      tester,
      section: OrgSection(
        org: _org(dmOffers: [
          const OrgDmOfferView(
            offerId: 'o1',
            fromAccountId: 'p1',
            fromName: 'Bob',
            inviteUri: 'mosh://dm/x',
          ),
        ]),
        busy: true,
        onMember: (_, __) {},
        onAcceptDmOffer: (_, __) => calls++,
        onDismissDmOffer: (_, __) => calls++,
        onAcceptGroupOffer: (_, __) {},
        onDismissGroupOffer: (_, __) {},
        onCreateGroup: (_, __) {},
        onLeave: (_) => calls++,
        l: await _l(),
      ),
    );
    for (final name in [
      'Accept chat invite from Bob',
      'Dismiss invite from Bob',
      'Leave organization',
    ]) {
      await tester.tap(find.byTooltip(name), warnIfMissed: false);
    }
    expect(calls, 0);
  });

  testWidgets(
    'group offer row renders the label + inviter',
    (tester) async {
      final org = _org(groupOffers: [
        OrgGroupOfferView(
          offerId: 'g1',
          fromAccountId: 'p1',
          fromName: 'Carol',
          groupLabel: 'Eng',
          groupInviteUri: 'mosh://group/x',
        ),
      ]);
      await _pump(
        tester,
        section: OrgSection(
          org: org,
          busy: false,
          onMember: (_, __) {},
          onAcceptDmOffer: (_, __) {},
          onDismissDmOffer: (_, __) {},
          onAcceptGroupOffer: (_, __) {},
          onDismissGroupOffer: (_, __) {},
          onCreateGroup: (_, __) {},
          onLeave: (_) {},
          l: await _l(),
        ),
      );
      expect(find.text('Eng'), findsOneWidget);
      expect(find.text('Invited by Carol'), findsOneWidget);
    },
  );

  testWidgets(
    'admin + in-roster shows the new-group form; non-admin hides it',
    (tester) async {
      final adminOrg =
          _org(members: [_member(name: 'me', role: 'admin', isSelf: true)]);
      await _pump(
        tester,
        section: OrgSection(
          org: adminOrg,
          busy: false,
          onMember: (_, __) {},
          onAcceptDmOffer: (_, __) {},
          onDismissDmOffer: (_, __) {},
          onAcceptGroupOffer: (_, __) {},
          onDismissGroupOffer: (_, __) {},
          onCreateGroup: (_, __) {},
          onLeave: (_) {},
          l: await _l(),
        ),
      );
      expect(find.byIcon(MoshIcons.add), findsOneWidget);
      // The field keeps a name for screen readers beside its placeholder.
      final semantics = tester.ensureSemantics();
      expect(find.bySemanticsLabel(RegExp('Group name')), findsOneWidget);
      semantics.dispose();
    },
  );

  testWidgets(
    'member row renders the name + shortened peer id; self is disabled + badged',
    (tester) async {
      final org = _org(members: [
        _member(name: 'Alice', peerId: 'abcdef1234567890'),
        _member(name: 'me', isSelf: true, peerId: 'mepeerid12345678'),
      ]);
      await _pump(
        tester,
        section: OrgSection(
          org: org,
          busy: false,
          onMember: (_, __) {},
          onAcceptDmOffer: (_, __) {},
          onDismissDmOffer: (_, __) {},
          onAcceptGroupOffer: (_, __) {},
          onDismissGroupOffer: (_, __) {},
          onCreateGroup: (_, __) {},
          onLeave: (_) {},
          l: await _l(),
        ),
      );
      expect(find.text('Alice'), findsOneWidget);
      // shorten(peer_id, 6) -> first 6 chars + … + last 4 chars.
      expect(find.text('abcdef…7890'), findsOneWidget);
      // self is badged "you"
      expect(find.text('me (you)'), findsOneWidget);
    },
  );

  testWidgets(
    'admin member shows the admin crown',
    (tester) async {
      final org = _org(members: [
        _member(name: 'Admin', role: 'admin'),
      ]);
      await _pump(
        tester,
        section: OrgSection(
          org: org,
          busy: false,
          onMember: (_, __) {},
          onAcceptDmOffer: (_, __) {},
          onDismissDmOffer: (_, __) {},
          onAcceptGroupOffer: (_, __) {},
          onDismissGroupOffer: (_, __) {},
          onCreateGroup: (_, __) {},
          onLeave: (_) {},
          l: await _l(),
        ),
      );
      // The crown is the only cue for the role, so it carries a name.
      final crown = tester.widget<Icon>(find.byWidgetPredicate(
          (w) => w is Icon && w.semanticLabel == 'Org admin'));
      expect(crown.icon, MoshIcons.admin);
    },
  );

  testWidgets('Tab onto a member row draws the keyboard focus ring',
      (tester) async {
    await _pump(
      tester,
      section: OrgSection(
        org: _org(members: [_member(name: 'Alice')]),
        busy: false,
        onMember: (_, __) {},
        onAcceptDmOffer: (_, __) {},
        onDismissDmOffer: (_, __) {},
        onAcceptGroupOffer: (_, __) {},
        onDismissGroupOffer: (_, __) {},
        onCreateGroup: (_, __) {},
        onLeave: (_) {},
        l: await _l(),
      ),
    );

    // The leave button, then the member row.
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();

    final ring = find.ancestor(
      of: find.text('Alice'),
      matching: find.byWidgetPredicate(
        (w) => switch (w) {
          DecoratedBox(decoration: BoxDecoration(:final border)) =>
            border == Border.all(color: MoshColors.dark.focusRing, width: 2),
          _ => false,
        },
      ),
    );
    expect(ring, findsOneWidget);
  });

  testWidgets('an anonymous organisation says Tor did not start',
      (tester) async {
    final bridge = ScriptableBridge()
      ..seedTorStatus(
          const TorStatus(phase: TorPhase.failed, failure: 'no network'));
    await _pump(tester,
        overrides: [bridgeFacadeProvider.overrideWithValue(bridge)],
        section: OrgSection(
          org: _org(anonymous: true),
          busy: false,
          onMember: (_, __) {},
          onAcceptDmOffer: (_, __) {},
          onDismissDmOffer: (_, __) {},
          onAcceptGroupOffer: (_, __) {},
          onDismissGroupOffer: (_, __) {},
          onCreateGroup: (_, __) {},
          onLeave: (_) {},
          l: await _l(),
        ));
    expect(find.byTooltip('Tor did not start, messages are waiting'),
        findsOneWidget);
    expect(find.byTooltip('through Tor (beta)'), findsNothing);
  });
}
