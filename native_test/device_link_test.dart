import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/device_link/devices_settings_section.dart';
import 'package:mosh/src/app/mosh_field.dart';
import 'package:mosh/src/app/mosh_theme.dart';
import 'package:mosh/src/rust/frb_generated.dart';
import 'package:mosh/src/rust/api/private_dm.dart' as setup;
import 'package:mosh/src/rust/api/device_link.dart' as link;
import 'package:mosh/src/rust/device_link/types.dart';

import '../test/support/pump.dart';
import 'support/native_peer.dart';

// The screen's own copy, so a wording change cannot fail this test.
final _l = lookupAppLocalizations(const Locale('en'));
const _peerName = 'Second desktop';

/// The text field standing under [label].
Finder _field(String label) => find.descendant(
    of: find.widgetWithText(MoshField, label),
    matching: find.byType(TextField));

void main() {
  late Directory appDir;

  setUpAll(() async {
    appDir = await Directory.systemTemp.createTemp('mosh-native-link-');
    const overrideLibrary = String.fromEnvironment('MOSH_CORE_TEST_LIBRARY');
    final platformLibrary = Platform.isWindows
        ? 'mosh-core/target/debug/mosh_core.dll'
        : Platform.isMacOS
            ? 'mosh-core/target/debug/libmosh_core.dylib'
            : 'mosh-core/target/debug/libmosh_core.so';
    final library = overrideLibrary.isEmpty ? platformLibrary : overrideLibrary;
    await RustLib.init(externalLibrary: ExternalLibrary.open(library));
    await setup.setAppDataDir(path: appDir.path);
    await setup.setHistoryDek(dek: List.filled(32, 77));
  });

  tearDownAll(() async {
    RustLib.dispose();
    // The native singleton retains the DB until this test process exits.
    // Unix permits removing open files; Windows cleanup runs after the process.
    if (!Platform.isWindows) await appDir.delete(recursive: true);
  });

  testWidgets(
      'real bridge creates a QR, rejects bad input and approves an independent desktop',
      (tester) async {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await pumpScreen(
        tester,
        Theme(
            data: moshThemeData,
            child: const Scaffold(
                body: SingleChildScrollView(
              child: Padding(
                  padding: EdgeInsets.all(16), child: DevicesSettingsSection()),
            ))),
        settle: false);
    await pumpUntil(tester, find.text(_l.deviceLinkJoin));
    await tapVisible(
        tester, find.widgetWithText(OutlinedButton, _l.deviceLinkConnectThis));
    await tester.enterText(_field(_l.deviceLinkPasteLabel), 'broken');
    await tapVisible(tester, find.byTooltip(_l.deviceLinkImport));
    await pumpUntil(tester, find.textContaining(_l.deviceLinkInvalidQr));
    await tapVisible(tester, find.text(_l.deviceLinkDecline));
    await pumpUntil(tester, find.text(_l.deviceLinkJoin));
    await tapVisible(tester, find.text(_l.deviceLinkJoin));
    await pumpUntil(tester, find.text(_l.deviceLinkCopy));
    final qr = await tester.runAsync(link.snapshot);
    expect(qr!.qrUri, startsWith('mosh://device-link/'));
    expect(qr.role, DeviceLinkRole.authorizing);
    final peer = await tester.runAsync(NativePeer.start);
    addTearDown(peer!.close);
    await tester.runAsync(() => peer.ask({
          'action': 'import',
          'argument': qr.qrUri,
          'name': _peerName,
        }));
    await pumpUntil(tester, find.text(_l.deviceLinkCodeLabel));
    final confirmation =
        await tester.runAsync(() => peer.waitPhase('AwaitingConfirmation'));
    await tester.enterText(_field(_l.deviceLinkCodeLabel), '000000000000');
    await tapVisible(tester, find.text(_l.deviceLinkApprove));
    await pumpUntil(tester, find.textContaining(_l.deviceLinkCodeMismatch));
    expect((await tester.runAsync(link.snapshot))!.devices.length, 1);
    await tester.enterText(_field(_l.deviceLinkCodeLabel),
        confirmation!['confirmation_code'] as String);
    await tapVisible(tester, find.text(_l.deviceLinkApprove));
    await pumpUntil(tester, find.textContaining(_l.deviceLinkSuccess));
    final linked = await tester.runAsync(link.snapshot);
    final other = await tester.runAsync(() => peer.waitPhase('Linked'));
    expect(linked!.userId, other!['user_id']);
    expect(linked.devices.length, 2);
    expect(find.text(_peerName), findsOneWidget);
    expect(linked.devices.map((d) => d.mossPeerId).toSet().length, 2);
    await tapVisible(tester, find.byTooltip(_l.deviceLinkRemove));
    await pumpUntil(tester, find.text(_l.deviceLinkRemoveTitle(_peerName)));
    await tapVisible(tester, find.text(_l.dialogCancel));
    expect((await tester.runAsync(link.snapshot))!.devices.length, 2);
    await tapVisible(tester, find.byTooltip(_l.deviceLinkRemove));
    await pumpUntil(tester, find.text(_l.deviceLinkRemoveTitle(_peerName)));
    await tapVisible(tester, find.text(_l.deviceLinkRemove));
    await pumpUntil(tester, find.text(_l.deviceLinkRemovalApplied));
    final removed = await tester.runAsync(link.snapshot);
    expect(removed!.devices.length, 1);
    expect(removed.revocations.single.state, DeviceRevocationState.applied);
    expect(removed.revocations.single.device.deviceId, other['own_device_id']);
    final revoked = await tester.runAsync(() async {
      final until = DateTime.now().add(const Duration(seconds: 40));
      while (DateTime.now().isBefore(until)) {
        final snapshot = await peer.ask({'action': 'snapshot'});
        if (snapshot['revoked'] == true) return snapshot;
        await Future<void>.delayed(const Duration(milliseconds: 100));
      }
      throw StateError('Independent desktop must receive the signed removal');
    });
    expect(revoked!['user_id'], linked.userId);
    await approveFreshPeer(tester, peer);
    await tester.runAsync(() => peer.ask({
          'action': 'revoke',
          'argument': linked.ownDeviceId,
        }));
    await requestFreshAccess(tester, peer, linked.userId);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}

Future<void> approveFreshPeer(WidgetTester tester, NativePeer peer) async {
  await tapVisible(tester, find.text(_l.deviceLinkJoin));
  await pumpUntil(tester, find.text(_l.deviceLinkCopy));
  final request = await tester.runAsync(link.snapshot);
  await tester.runAsync(() => peer.ask({
        'action': 'import',
        'argument': request!.qrUri,
        'name': _peerName,
      }));
  await pumpUntil(tester, find.text(_l.deviceLinkCodeLabel));
  final ready =
      await tester.runAsync(() => peer.waitPhase('AwaitingConfirmation'));
  await tester.enterText(
      _field(_l.deviceLinkCodeLabel), ready!['confirmation_code'] as String);
  await tapVisible(tester, find.text(_l.deviceLinkApprove));
  await pumpUntil(tester, find.textContaining(_l.deviceLinkSuccess));
  await tester.runAsync(() => peer.waitPhase('Linked'));
}

Future<void> requestFreshAccess(
    WidgetTester tester, NativePeer peer, String userId) async {
  await pumpUntil(tester, find.text(_l.deviceLinkFreshJoin));
  expect(find.textContaining(_l.deviceLinkRevokedBody), findsOneWidget);
  expect(find.byTooltip(_l.deviceLinkRemove), findsNothing);
  expect(find.text(_l.deviceLinkJoin), findsNothing);
  await tapVisible(tester, find.text(_l.deviceLinkFreshJoin));
  final request = await tester.runAsync(() => peer.ask({'action': 'qr'}));
  await tester.enterText(
      _field(_l.deviceLinkPasteLabel), request!['qr_uri'] as String);
  await tapVisible(tester, find.byTooltip(_l.deviceLinkImport));
  await pumpUntil(tester, find.text(_l.deviceLinkConfirmationHelp));
  final ready = await tester.runAsync(link.snapshot);
  await tester.runAsync(() =>
      peer.ask({'action': 'approve', 'argument': ready!.confirmationCode}));
  await pumpUntil(tester, find.textContaining(_l.deviceLinkSuccess));
  final joined = await tester.runAsync(link.snapshot);
  expect(joined!.revoked, isFalse);
  expect(joined.userId, userId);
  expect(joined.devices.length, 2);
}

Future<void> tapVisible(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.tap(target);
  await tester.pump();
}

Future<void> pumpUntil(WidgetTester tester, Finder target) async {
  final deadline = DateTime.now().add(const Duration(seconds: 40));
  while (target.evaluate().isEmpty) {
    if (!DateTime.now().isBefore(deadline)) {
      final snapshot = await tester.runAsync(link.snapshot);
      fail('Native UI must reach $target; '
          'phase=${snapshot?.phase}, error=${snapshot?.error}');
    }
    await tester.pump(const Duration(seconds: 1));
    await tester
        .runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
    await tester.pump();
  }
}
