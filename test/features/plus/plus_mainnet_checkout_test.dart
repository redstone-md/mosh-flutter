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
import 'package:flutter/foundation.dart';
import 'package:mosh/src/rust/plus/types.dart';
import '../../support/plus/mainnet_fakes.dart';
import '../../support/plus/platforms.dart';
import '../../support/pump.dart';
import 'package:mosh/src/rust/plus/recovery_types.dart';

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
  }, variant: plusDesktop);

  testWidgets('a screen reader hears which currency is chosen', (tester) async {
    final semantics = tester.ensureSemantics();
    await screen(tester, MainnetTestCommands());
    expect(find.bySemanticsLabel('Payment currency'), findsOneWidget);
    expect(tester.getSemantics(find.text('USDC')),
        isSemantics(label: 'USDC', isButton: true, isSelected: true));
    await tester.tap(find.text('CLXAI'));
    await tester.pumpAndSettle();
    expect(tester.getSemantics(find.text('CLXAI')),
        isSemantics(label: 'CLXAI', isSelected: true));
    expect(tester.getSemantics(find.text('USDC')),
        isSemantics(label: 'USDC', isSelected: false));
    semantics.dispose();
  });

  testWidgets(
      'the offer is one press away while a payment is awaited, and buys again',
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

    await tester.ensureVisible(find.text('Pay another way'));
    await tester.tap(find.text('Pay another way'));
    await tester.pumpAndSettle();
    expect(find.text('2575 CLXAI for 30 days'), findsOneWidget);
    expect(find.text('5 USDC for 30 days'), findsOneWidget);
    expect(find.text('Recover purchase'), findsOneWidget);
    native.selectedAsset = null;
    await tester.ensureVisible(find.text('Add 30 days'));
    await tester.tap(find.text('Add 30 days'));
    await tester.pumpAndSettle();
    expect(native.selectedAsset, 'USDC');
  });

  for (final status in [
    PlusPaymentStatus.awaitingPayment,
    PlusPaymentStatus.paid
  ]) {
    testWidgets('a ${status.name} order names its own token in its details',
        (tester) async {
      final native = MainnetTestCommands()..pending = _clxaiOrder(status);
      await screen(tester, native);
      final details = find.text('Payment details and terms').first;
      await tester.ensureVisible(details);
      await tester.tap(details);
      await tester.pumpAndSettle();
      expect(find.text(mainnetOrder['mint'] as String), findsOneWidget);
      expect(find.text('One payment, no automatic charges'), findsWidgets);
    });
  }

  testWidgets('a paid order inside its period is shown as being issued',
      (tester) async {
    final native = MainnetTestCommands()
      ..pending = _clxaiOrder(PlusPaymentStatus.paid);
    await screen(tester, native);
    expect(find.text(_issuing), findsOneWidget);
  });

  testWidgets('a paid order another device wrote waits for that device',
      (tester) async {
    final native = MainnetTestCommands()
      ..writtenElsewhere = true
      ..pending = _clxaiOrder(PlusPaymentStatus.paid);
    await screen(tester, native);
    expect(find.text(_issuing), findsNothing);
    expect(
        find.text(
            'Payment verified. Mosh+ arrives once the device where you started the purchase is online.'),
        findsOneWidget);
    expect(find.text('Check payment'), findsOneWidget);
  });

  testWidgets('a paid order that names no period yet is shown as being issued',
      (tester) async {
    final native = MainnetTestCommands()
      ..pending = _clxaiOrder(PlusPaymentStatus.paid, period: false);
    await screen(tester, native);
    expect(find.text(_issuing), findsOneWidget);
    expect(find.text('2575 CLXAI for 30 days'), findsOneWidget);
  });

  testWidgets('a paid order past its period leaves the card to the offer',
      (tester) async {
    final native = MainnetTestCommands()
      ..pending = _clxaiOrder(PlusPaymentStatus.paid,
          periodEnd: DateTime.now().subtract(const Duration(days: 1)));
    await screen(tester, native);
    expect(find.text(_issuing), findsNothing);
    expect(find.text('2575 CLXAI for 30 days'), findsNothing);
    expect(find.text('Add 30 days'), findsOneWidget);
  });

  testWidgets('a phone opens its wallet where the desktop shows a payment QR',
      (tester) async {
    final phone = defaultTargetPlatform == TargetPlatform.android;
    final native = MainnetTestCommands()
      ..pending = _clxaiOrder(PlusPaymentStatus.awaitingPayment);
    await screen(tester, native);
    expect(find.byType(QrImageView), phone ? findsNothing : findsOneWidget);
    expect(find.text('Open in wallet'), phone ? findsOneWidget : findsNothing);
    expect(find.text('Copy payment link'), findsOneWidget);
  }, variant: plusDesktopAndPhone);

  testWidgets('a Russian payment fits a narrow window with enlarged text',
      (tester) async {
    _narrow(tester);
    final container = await screen(tester, MainnetTestCommands(),
        locale: const Locale('ru'), textScale: 2);
    await container.read(plusProvider.notifier).purchase('CLXAI');
    await tester.pumpAndSettle();
    expect(find.text('Скопировать ссылку оплаты'), findsOneWidget);
    await tester.ensureVisible(find.text('Оплатить по-другому'));
    await tester.tap(find.text('Оплатить по-другому'));
    await tester.pumpAndSettle();
    expect(find.text('Восстановить покупку'), findsOneWidget);
    expect(tester.takeException(), isNull);
  }, variant: plusDesktopAndPhone);

  testWidgets('a Russian recovery fits a narrow window with enlarged text',
      (tester) async {
    _narrow(tester);
    final container = await screen(tester, MainnetTestCommands(),
        locale: const Locale('ru'), textScale: 2);
    await container.read(plusProvider.notifier).recover();
    await tester.pumpAndSettle();
    expect(find.text('Скопировать ссылку восстановления'), findsOneWidget);
    expect(tester.takeException(), isNull);
  }, variant: plusDesktopAndPhone);

  testWidgets('an open recovery session takes the place of the offer',
      (tester) async {
    await screen(tester, MainnetTestCommands());
    await tester.ensureVisible(find.text('Recover purchase'));
    await tester.tap(find.text('Recover purchase'));
    await tester.pumpAndSettle();
    expect(find.text('ABCDEF12'), findsOneWidget);
    expect(find.text('Add 30 days'), findsNothing);
    expect(find.text('Recover purchase'), findsNothing);
  });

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
  }, variant: plusDesktop);
}

void _narrow(WidgetTester tester) {
  tester.view.physicalSize = const Size(320, 2400);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}

const _issuing = 'Payment verified. Completing Mosh+ issuance…';

/// The order the test billing quotes, as the core holds it at [status]. Once
/// paid it names the period it bought, which runs to [periodEnd]: a month
/// ahead unless the test says otherwise. Without [period] it names none yet.
PlusOrder _clxaiOrder(PlusPaymentStatus status,
    {DateTime? periodEnd, bool period = true}) {
  final end = periodEnd ?? DateTime.now().add(const Duration(days: 30));
  final paid = period && status != PlusPaymentStatus.awaitingPayment;
  return PlusOrder(
      id: mainnetOrder['id'] as String,
      network: mainnetOrder['network'] as String,
      product: mainnetOrder['product'] as String,
      mint: mainnetOrder['mint'] as String,
      recipient: mainnetOrder['recipient'] as String,
      amountAtomic: mainnetOrder['amount_atomic'] as String,
      reference: mainnetOrder['reference'] as String,
      status: status,
      expiresAtMs: paid ? BigInt.from(end.millisecondsSinceEpoch) : null,
      validFromMs: paid
          ? BigInt.from(
              end.subtract(const Duration(days: 30)).millisecondsSinceEpoch)
          : null,
      paymentUri: mainnetOrder['payment_uri'] as String,
      asset: mainnetOrder['asset'] as String,
      tokenDecimals: mainnetOrder['token_decimals'] as int,
      accessToken: mainnetOrder['access_token'] as String);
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
