import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/routing/system_back_owner.dart';

/// Records what the framework tells Android about owning Back.
List<bool> _recordFrameworkHandlesBack(WidgetTester tester) {
  final reported = <bool>[];
  tester.binding.defaultBinaryMessenger
      .setMockMethodCallHandler(SystemChannels.platform, (call) async {
    if (call.method == 'SystemNavigator.setFrameworkHandlesBack') {
      reported.add(call.arguments as bool);
    }
    return null;
  });
  addTearDown(() => tester.binding.defaultBinaryMessenger
      .setMockMethodCallHandler(SystemChannels.platform, null));
  return reported;
}

Widget _owner({required bool claim}) => SystemBackOwner(
    holdsBack: () => false,
    child: SystemBackClaim(holds: claim, child: const SizedBox()));

void main() {
  testWidgets('a layer that is no route holds Back while it claims it',
      (tester) async {
    final reported = _recordFrameworkHandlesBack(tester);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);

    await tester.pumpWidget(_owner(claim: true));
    expect(reported.last, isTrue);

    await tester.pumpWidget(_owner(claim: false));
    const NavigationNotification(canHandlePop: false)
        .dispatch(tester.element(find.byType(SizedBox)));
    await tester.pump();
    expect(reported.last, isFalse);
  });
}
