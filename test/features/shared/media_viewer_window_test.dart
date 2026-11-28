// The media viewer inside the desktop window frame, whose title bar holds
// the window buttons and the room the window is dragged by.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/sessions/sessions_screen.dart';
import 'package:mosh/src/features/shared/media_viewer.dart';
import 'package:mosh/src/platform/desktop_window_controller.dart';
import 'package:mosh/src/routing/mosh_title_bar.dart';
import 'package:mosh/src/rust/conversation/attachments.dart';

import '../../support/desktop_window_platform.dart';
import '../../support/scriptable_gateway.dart';
import '../routing/shell_harness.dart';

void main() {
  testWidgets('the viewer opens under the window title bar, which stays usable',
      (tester) async {
    DesktopWindowPlatform().install();
    final window = (await DesktopWindowController.initialize(
        platform: TargetPlatform.windows))!;
    addTearDown(window.dispose);
    await pumpShellApp(tester,
        gateway: ScriptableGateway()
          ..seedSessions([shellSession(sessionId: 'alice-1', peer: 'Alice')]),
        physical: const Size(1280, 800),
        windowController: window);

    unawaited(showMediaViewer(
      context: tester.element(find.byType(SessionsScreen).first),
      descriptor: AttachmentDescriptor(
        attachmentId: 'notes',
        contentHash: 'hash',
        fileName: 'notes.txt',
        mime: 'text/plain',
        totalSize: BigInt.from(1024),
        thumbnailB64: null,
        voice: null,
      ),
      src: 'file:///downloads/notes.txt',
    ));
    await tester.pumpAndSettle();

    final bar = find.byType(MoshTitleBar);
    expect(bar.hitTestable(), findsOneWidget);
    final viewer = tester.getRect(find.byType(MediaViewer));
    expect(viewer.top, tester.getRect(bar).bottom);
    expect(viewer.bottom, 800);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(MediaViewer), findsNothing);
  });
}
