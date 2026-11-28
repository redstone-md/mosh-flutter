import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/app/mosh_switch.dart';
import 'package:mosh/src/features/plus/plus_provider.dart';
import 'package:mosh/src/features/plus/plus_settings_card.dart';
import 'package:qr_flutter/qr_flutter.dart';
import 'dart:ui' as ui;
import 'package:flutter/rendering.dart';
import 'package:mosh/src/features/device_link/qr_image.dart';
import '../../support/plus/mainnet_fakes.dart';
import '../../support/pump.dart';
import 'package:mosh/src/rust/plus/recovery_types.dart';

// A QR is for a wallet on another device: the desktop shows one, a phone
// opens its own wallet instead.
const _desktop = TargetPlatformVariant({TargetPlatform.windows});
const _desktopAndPhone =
    TargetPlatformVariant({TargetPlatform.windows, TargetPlatform.android});

void main() {
  testWidgets(
      'paused sales disable new payment QR while keeping recovery available',
      (tester) async {
    final native = MainnetTestCommands();
    await screen(tester, native, salesEnabled: false);
    expect(tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
        isNull);
    expect(find.text('Purchases paused'), findsOneWidget);
    expect(
        tester
            .widget<TextButton>(
                find.widgetWithText(TextButton, 'Recover purchase'))
            .onPressed,
        isNotNull);
  });
  testWidgets(
      'an active subscriber can renew in CLXAI without losing the current badge setting',
      (tester) async {
    final native = MainnetTestCommands();
    await screen(tester, native);
    expect(find.textContaining('Devnet'), findsNothing);
    await tester.tap(find.text('CLXAI'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Add 30 days'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add 30 days'));
    await tester.pumpAndSettle();
    expect(native.selectedAsset, 'CLXAI');
    expect(await readQr(tester), mainnetOrder['payment_uri']);
    expect(
        tester.widget<MoshSwitchRow>(find.byType(MoshSwitchRow)).value, isTrue);
  }, variant: _desktop);

  testWidgets(
      'a payment being awaited takes the place of the offer and names its own token',
      (tester) async {
    final native = MainnetTestCommands();
    await screen(tester, native);
    await tester.tap(find.text('CLXAI'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Add 30 days'));
    await tester.tap(find.text('Add 30 days'));
    await tester.pumpAndSettle();

    expect(find.text('2575 CLXAI for 30 days'), findsOneWidget);
    expect(find.text('Add 30 days'), findsNothing);
    final details = find.text('Payment details and terms');
    await tester.ensureVisible(details);
    await tester.tap(details);
    await tester.pumpAndSettle();
    expect(find.text(mainnetOrder['mint'] as String), findsOneWidget);
  });

  testWidgets(
      'Russian payment and recovery fit a narrow window with enlarged text',
      (tester) async {
    tester.view.physicalSize = const Size(320, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final native = MainnetTestCommands();
    final container =
        await screen(tester, native, locale: const Locale('ru'), textScale: 2);
    await container.read(plusProvider.notifier).purchase('CLXAI');
    await tester.pumpAndSettle();
    expect(find.text('Скопировать ссылку оплаты'), findsOneWidget);
    expect(tester.takeException(), isNull);

    native.pending = null;
    await container.read(plusProvider.notifier).recover();
    await tester.pumpAndSettle();
    expect(find.text('Скопировать ссылку восстановления'), findsOneWidget);
    expect(tester.takeException(), isNull);
  }, variant: _desktopAndPhone);

  testWidgets('a lapsed recovery can be started again', (tester) async {
    final native = MainnetTestCommands()
      ..recovery = PlusRecoverySession(
          id: 'session',
          pollToken: 'private-poll-token',
          publicKeyB64: 'public-key',
          code: 'ABCDEF12',
          expiresAtMs: BigInt.from(DateTime.now().millisecondsSinceEpoch - 1),
          orders: const [],
          completedOrders: 0);
    await screen(tester, native);
    expect(find.textContaining('expired'), findsOneWidget);
    await tester.ensureVisible(find.text('Recover purchase'));
    await tester.tap(find.text('Recover purchase'));
    await tester.pumpAndSettle();
    expect(find.text('ABCDEF12'), findsOneWidget);
    expect(find.textContaining('expired'), findsNothing);
  });

  testWidgets(
      'wallet recovery shows its pairing code and a public QR without the polling capability',
      (tester) async {
    final native = MainnetTestCommands();
    final billing = RecoveryRefreshBilling();
    await screen(tester, native, billing: billing);
    await tester.ensureVisible(find.text('Recover purchase'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Recover purchase'));
    await tester.pumpAndSettle();
    expect(find.text('ABCDEF12'), findsOneWidget);
    expect(await readQr(tester), 'https://billing.example/recover/session');
    expect(find.textContaining('private-poll-token'), findsNothing);
    await tester.ensureVisible(find.text('Refresh status'));
    await tester.tap(find.text('Refresh status'));
    await tester.pumpAndSettle();
    expect(billing.recoveryChecks, 1);
  }, variant: _desktop);
}

Future<ProviderContainer> screen(
    WidgetTester tester, MainnetTestCommands native,
    {bool salesEnabled = true,
    MainnetTestBilling? billing,
    Locale? locale,
    double textScale = 1}) async {
  final container = ProviderContainer(overrides: [
    plusConfigProvider.overrideWithValue(mainnetConfig),
    plusCommandsProvider.overrideWithValue(native),
    plusBillingProvider.overrideWithValue(
        (billing ?? MainnetTestBilling())..enabled = salesEnabled),
    plusPollIntervalProvider.overrideWithValue(null),
  ]);
  addTearDown(container.dispose);
  await pumpScreen(
      tester,
      Builder(
          builder: (context) => Localizations.override(
              context: context,
              locale: locale,
              child: MediaQuery(
                  data: MediaQuery.of(context)
                      .copyWith(textScaler: TextScaler.linear(textScale)),
                  child: const Scaffold(
                      body: SingleChildScrollView(
                          child: RepaintBoundary(
                              key: ValueKey('mainnet-card'),
                              child: PlusSettingsCard())))))),
      container: container);
  return container;
}

class RecoveryRefreshBilling extends MainnetTestBilling {
  int recoveryChecks = 0;
  @override
  Future<Map<String, dynamic>> recoveryStatus(PlusRecoverySession session,
      {String? after}) async {
    recoveryChecks++;
    return {...await startRecovery(mainnetSeries, session), 'orders': []};
  }
}

Future<String?> readQr(WidgetTester tester) async {
  expect(find.byType(QrImageView), findsOneWidget);
  await tester.ensureVisible(find.byType(QrImageView));
  await tester.pumpAndSettle();
  final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(const ValueKey('mainnet-card')));
  return tester.runAsync(() async {
    final image = await boundary.toImage();
    final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
    final decoded = await decodeDeviceQr(bytes!.buffer.asUint8List());
    image.dispose();
    return decoded;
  });
}
