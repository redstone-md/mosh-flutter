import 'package:wakelock_plus/wakelock_plus.dart';
import 'package:wakelock_plus_platform_interface/wakelock_plus_platform_interface.dart';

/// The platform's keep-awake switch, recording every call the app makes to
/// it. [install] puts it in place of the real one.
class FakeScreenAwake extends WakelockPlusPlatformInterface {
  final toggles = <bool>[];

  /// Set to make the platform refuse, as Linux does without a screen saver
  /// service.
  Object? refusal;

  bool get awake => toggles.lastOrNull ?? false;

  @override
  Future<void> toggle({required bool enable}) async {
    toggles.add(enable);
    if (refusal case final refusal?) throw refusal;
  }

  @override
  Future<bool> get enabled async => awake;

  static FakeScreenAwake install() {
    final fake = FakeScreenAwake();
    wakelockPlusPlatformInstance = fake;
    return fake;
  }
}
