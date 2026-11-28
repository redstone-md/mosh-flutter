import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

/// A QR is for a wallet on another device: the desktop shows one, a phone
/// opens its own wallet instead. Tests that read the QR run as the desktop.
const plusDesktop = TargetPlatformVariant({TargetPlatform.windows});

/// Both forms of the Mosh+ card: with the QR and with the wallet button.
const plusDesktopAndPhone =
    TargetPlatformVariant({TargetPlatform.windows, TargetPlatform.android});
