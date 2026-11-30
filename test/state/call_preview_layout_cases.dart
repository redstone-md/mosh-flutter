import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/state/call_preview_layout_provider.dart';

void main() {
  test('the corner and size come back from a fresh store, junk as default',
      () async {
    final dir = await Directory.systemTemp.createTemp('mosh-call-preview-');
    addTearDown(() => dir.delete(recursive: true));
    final file = File('${dir.path}/call-preview-layout');
    for (final junk in ['[1]', '{"corner": "middle", "share": -1}', 'nope']) {
      await file.writeAsString(junk);
      expect(CallPreviewLayoutStore(dir).read(), const CallPreviewLayout(),
          reason: junk);
    }
    const chosen =
        CallPreviewLayout(corner: CallPreviewCorner.topLeft, share: 0.25);
    await CallPreviewLayoutStore(dir).write(chosen);
    expect(CallPreviewLayoutStore(dir).read(), chosen);
  });
}
