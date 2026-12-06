import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:go_router/go_router.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/device_link/device_qr_scanner.dart';
import 'package:mosh/src/features/device_link/qr_image.dart';
import 'package:mosh/src/features/onboarding/link_joiner.dart'
    show InPersonLink;
import 'package:mosh/src/features/shared/conversation_action_error.dart';
import 'package:mosh/src/features/shared/inline_error.dart';
import 'package:mosh/src/invite/invite_detection.dart';
import 'package:mosh/src/routing/app_router.dart';

/// Reads a contact address or invite from a QR: with the camera on a phone,
/// from an image on a desktop. A Mosh link opens the join step, as a pasted
/// or deep-linked one does; anything else is explained in place.
class ContactQrScan extends StatefulWidget {
  const ContactQrScan({super.key});

  @override
  State<ContactQrScan> createState() => _ContactQrScanState();
}

class _ContactQrScanState extends State<ContactQrScan> {
  bool _reading = false;
  String? _error;

  bool get _phone => MoshControl.touch(defaultTargetPlatform);

  /// The scanner covers the whole screen, not only the chat pane.
  Future<String?> _scan() =>
      Navigator.of(context, rootNavigator: true).push<String>(MaterialPageRoute(
          builder: (_) => const DeviceQrScanner(copy: _scanCopy)));

  Future<void> _read() async {
    final l = AppLocalizations.of(context)!;
    setState(() {
      _reading = true;
      _error = null;
    });
    String? text, error;
    try {
      text = (await (_phone ? _scan() : pickQrImage()))?.trim();
      if (text != null && !_opens(detectInvite(text).kind)) {
        error = l.contactQrNotMosh;
      }
    } on FormatException {
      error = l.contactQrUnreadable;
    } catch (failure) {
      // The platform picker or the file read failed.
      error = ConversationActionError.of(failure).describe(l);
    } finally {
      if (mounted) {
        setState(() {
          _reading = false;
          _error = error;
        });
      }
    }
    if (!mounted || text == null || error != null) return;
    // The camera reads a screen held up in front of it; an image could have
    // come from anywhere.
    context.go(AppRoutes.join, extra: _phone ? InPersonLink(text) : text);
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      OutlinedButton.icon(
        onPressed: _reading ? null : _read,
        icon: Icon(_phone ? MoshIcons.scan : MoshIcons.image),
        label: Text(_phone ? l.contactQrScan : l.deviceLinkImportImage),
      ),
      if (_error case final error?) ...[
        const SizedBox(height: MoshSpace.s3),
        InlineError(message: error),
      ],
    ]);
  }
}

/// Whether a link of [kind] is one the join step opens.
bool _opens(InviteDetectionKind kind) =>
    kind != InviteDetectionKind.empty && kind != InviteDetectionKind.unknown;

QrScanCopy _scanCopy(AppLocalizations l) => (
      hint: l.contactQrScanHint,
      denied: l.contactQrCameraDenied,
      unavailable: l.contactQrCameraUnavailable,
      fallback: l.dialogCancel,
    );
