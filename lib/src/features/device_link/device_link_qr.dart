import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:qr_flutter/qr_flutter.dart';

const _preferredModulePixels = 4;

/// The quiet zone a QR needs around it to be read, in modules.
const _quietModules = 4;

/// Whole pixel modules keep dense pairing screenshots readable.
class DeviceLinkQr extends StatelessWidget {
  const DeviceLinkQr({required this.uri, required this.label, super.key});
  final String uri;
  final String label;

  @override
  Widget build(BuildContext context) {
    final qr = QrValidator.validate(
            data: uri,
            version: QrVersions.auto,
            errorCorrectionLevel: QrErrorCorrectLevel.L)
        .qrCode!;
    return LayoutBuilder(builder: (context, constraints) {
      // The quiet zone shrinks with the modules, so a narrow box still
      // holds the whole code.
      final modulePixels =
          (constraints.maxWidth / (qr.moduleCount + 2 * _quietModules))
              .floor()
              .clamp(1, _preferredModulePixels);
      final padding = (_quietModules * modulePixels).toDouble();
      final size = qr.moduleCount * modulePixels + 2 * padding;
      // A box narrower than the code gets no inset; the code shrinks to fit.
      final left =
          math.max(0.0, ((constraints.maxWidth - size) / 2).floorToDouble());
      return Padding(
          padding: EdgeInsets.only(left: left),
          child: Align(
              alignment: Alignment.topLeft,
              heightFactor: 1,
              child: Container(
                  decoration: BoxDecoration(
                    color: Colors.white,
                    borderRadius: BorderRadius.circular(MoshRadius.medium),
                  ),
                  clipBehavior: Clip.antiAlias,
                  child: QrImageView.withQr(
                      qr: qr,
                      size: size,
                      padding: EdgeInsets.all(padding),
                      backgroundColor: Colors.white,
                      semanticsLabel: label))));
    });
  }
}
