// Reading a contact address or invite QR from "Start a private chat",
// through the app's real routes: the camera on a phone, an image on a
// desktop. Only the camera and file picker are faked; QR reading is real.
import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:camera_platform_interface/camera_platform_interface.dart';
import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show PlatformException;
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:image/image.dart' as img;
import 'package:zxing2/qrcode.dart';

import 'package:mosh/src/routing/app_router.dart';
import '../../support/file_picker.dart';
import '../../support/scanner_platform.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/start_menu.dart';

const _step = 'Start a private chat';
final _phones =
    TargetPlatformVariant({TargetPlatform.android, TargetPlatform.iOS});

/// Completes when the first route leaves the root navigator: the scanner
/// handing back what it read.
class _Pops extends NavigatorObserver {
  final first = Completer<void>();

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    if (!first.isCompleted) first.complete();
  }
}

ScannerPlatform _install(ScannerPlatform hardware) {
  final previous = CameraPlatform.instance;
  CameraPlatform.instance = hardware;
  addTearDown(() {
    CameraPlatform.instance = previous;
    hardware.frames.close();
  });
  return hardware;
}

/// Opens the scanner from the step and shows it a QR holding [text].
Future<GoRouter> _scan(WidgetTester tester, String text) async {
  late GoRouter router;
  await tester.runAsync(() async {
    final hardware = _install(ScannerPlatform());
    final pops = _Pops();
    router = await pumpStartStep(tester, _step,
        bridge: ScriptableBridge(), observers: [pops]);
    await tester.tap(find.text('Scan QR'));
    await tester.pumpAndSettle();
    await hardware.streaming;
    hardware.frames.add(qrCameraFrame(text));
    await pops.first.future;
    await tester.pumpAndSettle();
  });
  return router;
}

/// A PNG screenshot of a QR holding [text].
Uint8List _qrPng(String text) {
  final matrix = Encoder.encode(text, ErrorCorrectionLevel.l).matrix!;
  const scale = 6, quiet = 4;
  final image = img.Image(
      width: (matrix.width + 2 * quiet) * scale,
      height: (matrix.height + 2 * quiet) * scale)
    ..clear(img.ColorRgb8(255, 255, 255));
  for (var y = 0; y < matrix.height; y++) {
    for (var x = 0; x < matrix.width; x++) {
      if (matrix.get(x, y) != 1) continue;
      img.fillRect(image,
          x1: (x + quiet) * scale,
          y1: (y + quiet) * scale,
          x2: (x + quiet + 1) * scale - 1,
          y2: (y + quiet + 1) * scale - 1,
          color: img.ColorRgb8(0, 0, 0));
    }
  }
  return img.encodePng(image);
}

/// A one-time invite in the compact form a created invite carries. Only its
/// shape is read here; the core verifies it on Connect.
String _compactInvite() {
  // Token and onion flags, as an installation with an onion address issues.
  final bytes = Uint8List(250)
    ..[0] = 1
    ..[1] = 6;
  for (var i = 2; i < 82; i++) {
    bytes[i] = i;
  }
  return 'mosh://invite/${base64Url.encode(bytes).replaceAll('=', '')}';
}

String _location(GoRouter router) =>
    router.routeInformationProvider.value.uri.path;

void main() {
  for (final (kind, link, detected) in [
    ('contact address', 'mosh://contact/AQBhbmlh', 'Contact address detected'),
    ('one-time invite', _compactInvite(), 'Private chat invite detected'),
  ]) {
    testWidgets('a scanned $kind opens the join step as a pasted link does',
        (tester) async {
      final router = await _scan(tester, link);
      expect(_location(router), AppRoutes.join);
      expect(find.text(link), findsOneWidget);
      expect(find.text(detected), findsOneWidget);
    }, variant: _phones);
  }

  testWidgets('a QR without a Mosh link says so and stays on the step',
      (tester) async {
    final router = await _scan(tester, 'https://example.com/menu');
    expect(_location(router), AppRoutes.chat);
    expect(find.textContaining('no Mosh link'), findsOneWidget);
  }, variant: _phones);

  testWidgets('a camera Mosh may not use is explained; leaving stays put',
      (tester) async {
    _install(ScannerPlatform(errorCode: 'CameraAccessDenied'));
    final router =
        await pumpStartStep(tester, _step, bridge: ScriptableBridge());
    await tester.tap(find.text('Scan QR'));
    await tester.pumpAndSettle();
    expect(find.text('Mosh cannot use the camera'), findsOneWidget);
    expect(find.textContaining("phone's settings"), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(_location(router), AppRoutes.chat);
    expect(find.text('Scan QR'), findsOneWidget);
  }, variant: _phones);

  testWidgets('a desktop opens a picked QR image as a pasted link',
      (tester) async {
    const link = 'mosh://contact/AQBhbmlh';
    final previous = FilePickerPlatform.instance;
    FilePickerPlatform.instance = TestFilePicker(_qrPng(link));
    addTearDown(() => FilePickerPlatform.instance = previous);
    late GoRouter router;
    await tester.runAsync(() async {
      router = await pumpStartStep(tester, _step, bridge: ScriptableBridge());
      final joined = Completer<void>();
      void onRoute() {
        if (_location(router) == AppRoutes.join && !joined.isCompleted) {
          joined.complete();
        }
      }

      router.routeInformationProvider.addListener(onRoute);
      addTearDown(
          () => router.routeInformationProvider.removeListener(onRoute));
      await tester.tap(find.text('Choose QR image'));
      await joined.future;
      await tester.pumpAndSettle();
    });
    expect(find.text(link), findsOneWidget);
    expect(find.text('Contact address detected'), findsOneWidget);
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

  testWidgets('a desktop image too large to hold a QR says so and stays put',
      (tester) async {
    final previous = FilePickerPlatform.instance;
    FilePickerPlatform.instance =
        TestFilePicker(Uint8List(8), size: 11 * 1024 * 1024);
    addTearDown(() => FilePickerPlatform.instance = previous);
    final router =
        await pumpStartStep(tester, _step, bridge: ScriptableBridge());
    await tester.tap(find.text('Choose QR image'));
    await tester.pumpAndSettle();
    expect(_location(router), AppRoutes.chat);
    expect(find.text('No QR found in this image. Choose another one.'),
        findsOneWidget);
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

  testWidgets('a picker that fails says so in place', (tester) async {
    final previous = FilePickerPlatform.instance;
    FilePickerPlatform.instance = _FailingPicker();
    addTearDown(() => FilePickerPlatform.instance = previous);
    final router =
        await pumpStartStep(tester, _step, bridge: ScriptableBridge());
    await tester.tap(find.text('Choose QR image'));
    await tester.pumpAndSettle();
    expect(_location(router), AppRoutes.chat);
    expect(find.textContaining('no file dialog'), findsOneWidget);
    expect(find.text('Choose QR image'), findsOneWidget);
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));
}

/// A file picker whose platform dialog fails to open.
class _FailingPicker extends FilePickerPlatform {
  @override
  Future<FilePickerResult?> pickFiles({
    String? dialogTitle,
    String? initialDirectory,
    FileType type = FileType.any,
    List<String>? allowedExtensions,
    dynamic Function(FilePickerStatus)? onFileLoading,
    int compressionQuality = 0,
    bool allowMultiple = false,
    bool withData = false,
    bool withReadStream = false,
    bool lockParentWindow = false,
    bool readSequential = false,
    bool cancelUploadOnWindowBlur = true,
    AndroidSAFOptions? androidSafOptions,
  }) =>
      throw PlatformException(code: 'unavailable', message: 'no file dialog');
}
