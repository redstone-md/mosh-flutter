import 'package:camera/camera.dart';
import 'package:flutter/material.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_theme.dart';
import 'package:mosh/src/features/settings/settings_card.dart';
import 'package:mosh/src/features/shared/page_header.dart';

import 'qr_image.dart';

enum _CameraFailure { denied, unavailable }

/// The camera plugin's errors for a camera Mosh may not use. iOS asks only
/// once, then refuses without a prompt; Screen Time can restrict it.
const _deniedCodes = {
  'CameraAccessDenied',
  'CameraAccessDeniedWithoutPrompt',
  'CameraAccessRestricted',
};

/// The side of the Scanner card's finder: the square drawn over the middle
/// of the camera's picture to show where to hold the QR.
const _finder = 240.0;

/// What the scanner says around the camera, for the link it reads: where to
/// point it, why it is off and the way back to the other ways in.
typedef QrScanCopy = ({
  String hint,
  String denied,
  String unavailable,
  String fallback,
});

/// The scanner's words when it reads a device link.
QrScanCopy deviceLinkScanCopy(AppLocalizations l) => (
      hint: l.deviceLinkScanHint,
      denied: l.deviceLinkCameraDenied,
      unavailable: l.deviceLinkCameraUnavailable,
      fallback: l.deviceLinkCameraFallback,
    );

/// The scanner owns camera lifecycle and permissions. It returns the first
/// QR text it reads; the caller validates it.
///
/// Frames come from the platform camera (CameraX on Android, AVFoundation on
/// iOS) and are decoded by zxing2, so the scanner needs no Google Play
/// Services.
class DeviceQrScanner extends StatefulWidget {
  const DeviceQrScanner(
      {super.key,
      this.decodeFrame = decodeQrFrame,
      this.copy = deviceLinkScanCopy});

  final Future<String?> Function(QrFrame frame) decodeFrame;
  final QrScanCopy Function(AppLocalizations l) copy;

  @override
  State<DeviceQrScanner> createState() => _DeviceQrScannerState();
}

class _DeviceQrScannerState extends State<DeviceQrScanner>
    with WidgetsBindingObserver {
  CameraController? _camera;
  _CameraFailure? _failure;
  bool _foreground = true;
  bool _opening = false;
  bool _decoding = false;
  bool _returned = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _start();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _foreground = false;
    _camera?.dispose();
    _camera = null;
    super.dispose();
  }

  /// The camera plugin leaves lifecycle to the app: release the camera when
  /// Mosh leaves the foreground and open it again on return.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.inactive) {
      _foreground = false;
      final camera = _camera;
      if (camera == null) return;
      setState(() => _camera = null);
      camera.dispose();
    } else if (state == AppLifecycleState.resumed) {
      _foreground = true;
      _start();
    }
  }

  /// Opens the back camera and streams its frames. One open runs at a time;
  /// when the app left the foreground meanwhile, it opens again on return.
  Future<void> _start() async {
    if (_opening || _camera != null || _failure != null || !mounted) return;
    _opening = true;
    CameraController? camera;
    try {
      final cameras = await availableCameras();
      if (!_foreground || !mounted) return;
      if (cameras.isEmpty) return _fail(_CameraFailure.unavailable);
      camera = _camera = CameraController(
          cameras.firstWhere((c) => c.lensDirection == CameraLensDirection.back,
              orElse: () => cameras.first),
          ResolutionPreset.medium,
          enableAudio: false,
          imageFormatGroup: ImageFormatGroup.yuv420);
      await camera.initialize();
      if (_camera != camera) return;
      await camera.startImageStream(_scan);
      setState(() {});
    } on CameraException catch (error) {
      // Closing the camera mid-open fails the open; that is not a failure.
      if (camera == null || _camera == camera) {
        _camera = null;
        camera?.dispose();
        _fail(_deniedCodes.contains(error.code)
            ? _CameraFailure.denied
            : _CameraFailure.unavailable);
      }
    } finally {
      _opening = false;
    }
    if (_foreground && _camera == null) _start();
  }

  void _fail(_CameraFailure failure) {
    if (mounted) setState(() => _failure = failure);
  }

  /// Decodes one frame at a time; frames that arrive meanwhile are dropped.
  Future<void> _scan(CameraImage image) async {
    if (_decoding || _returned) return;
    _decoding = true;
    final luma = image.planes.first;
    final String? uri;
    try {
      uri = await widget.decodeFrame(QrFrame(luma.bytes,
          width: image.width,
          height: image.height,
          rowStride: luma.bytesPerRow));
    } finally {
      _decoding = false;
    }
    if (uri == null || uri.isEmpty || _returned || !mounted) return;
    _returned = true;
    Navigator.of(context).pop(uri);
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final copy = widget.copy(l);
    final camera = _camera;
    return Scaffold(
      // The header's title names the route to a screen reader, as an app
      // bar's would.
      body: Semantics(
        scopesRoute: true,
        namesRoute: true,
        explicitChildNodes: true,
        label: l.deviceLinkScanTitle,
        child: SafeArea(
          minimum: const EdgeInsets.fromLTRB(
              MoshSpace.s4, MoshSpace.s1, MoshSpace.s4, MoshSpace.s4),
          child:
              Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            PageHeader(
                title: l.deviceLinkScanTitle,
                onBack: () => Navigator.of(context).pop(),
                backTooltip: l.onboardBack),
            Expanded(child: _picture(l, copy, camera)),
            _foot(copy, hint: _failure == null),
          ]),
        ),
      ),
    );
  }

  Widget _picture(
          AppLocalizations l, QrScanCopy copy, CameraController? camera) =>
      switch (_failure) {
        _CameraFailure.denied =>
          _CameraOff(title: l.deviceLinkCameraDeniedTitle, line: copy.denied),
        _CameraFailure.unavailable => _CameraOff(
            title: l.deviceLinkCameraUnavailableTitle, line: copy.unavailable),
        null => camera != null && camera.value.isInitialized
            ? _view(camera)
            : const SizedBox.expand(),
      };

  /// The camera's picture with the finder over its middle: where to hold
  /// the QR. The whole picture is read, not only what the finder frames.
  Widget _view(CameraController camera) =>
      Stack(alignment: Alignment.center, children: [
        CameraPreview(camera),
        // A square, smaller where the picture is: a phone on its side.
        IgnorePointer(
          child: ConstrainedBox(
            constraints:
                const BoxConstraints(maxWidth: _finder, maxHeight: _finder),
            child: AspectRatio(
              aspectRatio: 1,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  border: Border.all(
                      color: MoshColors.of(context).onSurface,
                      width: MoshBorder.thick),
                  borderRadius:
                      const BorderRadius.all(Radius.circular(MoshRadius.large)),
                ),
              ),
            ),
          ),
        ),
      ]);

  /// The way out to the other ways of reading the link and, with [hint],
  /// what to do with the camera while it is open.
  Widget _foot(QrScanCopy copy, {required bool hint}) => SettingsSurface(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          if (hint) ...[
            Text(copy.hint, textAlign: TextAlign.center),
            const SizedBox(height: MoshSpace.s1),
          ],
          TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: Text(copy.fallback)),
        ]),
      );
}

/// What stands in for a picture the camera cannot give: why, under a mark,
/// and what to do instead.
class _CameraOff extends StatelessWidget {
  const _CameraOff({required this.title, required this.line});
  final String title;
  final String line;

  /// The widest the words are set.
  static const _width = 280.0;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final quiet = MoshColors.of(context).onSurfaceVariant;
    // Scrolls where a low screen or large text leaves it no room.
    return Center(
      child: SingleChildScrollView(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: _width),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Icon(MoshIcons.videoOff, size: MoshSpace.s10, color: quiet),
            const SizedBox(height: MoshSpace.s3),
            Text(title, textAlign: TextAlign.center, style: text.titleMedium),
            const SizedBox(height: MoshSpace.s1),
            Text(line,
                textAlign: TextAlign.center,
                style: text.bodyMedium!.copyWith(color: quiet)),
          ]),
        ),
      ),
    );
  }
}
