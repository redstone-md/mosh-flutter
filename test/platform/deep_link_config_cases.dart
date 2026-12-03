// The phones' deep-link platform config, pinned by tests (MOSH-171).
//
// Mosh takes mosh:// links through app_links and opens /join with the link
// (mosh_deep_link.dart). Flutter's own deep linking, on by default since
// Flutter 3.27 when the key is absent, also hands the link to the router
// as a location, which no route matches: Android 0.32.0 showed "Page Not
// Found" for mosh://contact links once the activity became singleTask and
// links arrived through onNewIntent. The failure shows only on a device.
//
// Real files, no fixtures: the test reads the shipped config.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Android leaves mosh:// links to app_links, not the router', () {
    final manifest =
        File('android/app/src/main/AndroidManifest.xml').readAsStringSync();
    // FlutterActivity reads the flag from its own activity's meta-data only.
    final activity = RegExp(
            r'<activity[^>]*android:name="\.MainActivity"[\s\S]*?</activity>')
        .stringMatch(manifest);
    final flag = RegExp(r'<meta-data[^>]*"flutter_deeplinking_enabled"[^>]*>')
        .stringMatch(activity ?? '');
    expect(flag, contains('android:value="false"'));
  });

  test('iOS leaves mosh:// links to app_links, not the router', () {
    final plist = File('ios/Runner/Info.plist').readAsStringSync();
    expect(plist,
        matches(RegExp(r'<key>FlutterDeepLinkingEnabled</key>\s*<false/>')));
  });
}
