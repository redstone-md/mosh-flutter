import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/lock/mosh_lock_screen.dart';
import '../../support/pump.dart';

// Which state each error leaves is LockState.afterFailure's, in
// lock_state_cases.dart; this is the screen showing one after a retry.
void main() {
  testWidgets('retry classifies DEK_STORAGE_UNAVAILABLE without exposing chats',
      (tester) async {
    var swaps = 0;
    await pumpScreen(
        tester,
        MoshLockScreen(
            retry: () async =>
                throw PlatformException(code: 'DEK_STORAGE_UNAVAILABLE'),
            swapTo: (_) => swaps++,
            nextApp: const SizedBox()));
    await tester.tap(find.text('Retry'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Authentication failed repeatedly.'),
        findsOneWidget);
    expect(swaps, 0);
  });
}
