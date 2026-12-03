import 'package:fake_async/fake_async.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/wake/request_wake.dart';
import 'package:mosh/src/features/wake/wake_client.dart';
import 'package:mosh/src/features/wake/wake_registration.dart';
import 'package:mosh/src/features/wake/wake_sender.dart';
import 'package:mosh/src/features/wake/wake_services.dart';
import 'package:mosh/src/rust/api/wake.dart';
import 'package:mosh/src/rust/conversation/wake/preview.dart';
import 'package:mosh/src/rust/contact_address/wake_rotations.dart';
import 'package:mosh/src/rust/frb_generated.dart';
import 'package:mosh/src/state/notifications_provider.dart';

final _service = Uri.parse('https://wake.example');

/// The DM runtime's wake calls, as the account's address book answers them.
class _Runtime implements RustLibApi {
  String? secret = 'secret-1';
  Object? previewsFailure;
  Object? takeFailure;
  final rotations = <WakeRotation>[];
  final rotated = <String>[];
  final notes = <String>[];

  @override
  Future<String?> crateApiWakeContactRequestWakeSecret() async => secret;
  @override
  Future<List<WakeRotation>> crateApiWakeContactWakeRotations() async =>
      List.of(rotations);
  @override
  Future<void> crateApiWakeContactWakeRotated({required String from}) async {
    rotated.add(from);
    rotations.removeWhere((rotation) => rotation.from == from);
  }

  @override
  Future<void> crateApiWakeNoteWakeRegistration(
          {required String problem}) async =>
      notes.add(problem);
  @override
  Future<void> crateApiWakeSetWakeService({required String service}) async {}
  @override
  Future<List<WakeRequest>> crateApiWakeTakeWakeRequests() async =>
      takeFailure == null ? [] : throw takeFailure!;
  @override
  Future<List<PreviewChat>> crateApiWakePreviewChats() async =>
      previewsFailure == null ? [] : throw previewsFailure!;

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

/// The wake service as the app's client sees it: takes every call.
class _Client extends WakeClient {
  final calls = <String>[];

  @override
  Future<RequestOutcome> joinRequest(
      WakeRegistration registration, String secret) async {
    calls.add('join ${registration.handle} $secret');
    return RequestOutcome.accepted;
  }

  @override
  Future<RequestOutcome> rotateRequest(
      Uri service, WakeRotation rotation) async {
    calls.add('rotate ${rotation.from} ${rotation.to}');
    return RequestOutcome.accepted;
  }
}

/// A phone registered with the service that has no push token yet.
class _Phone implements WakeDevice {
  @override
  void Function()? onTokens;
  @override
  Future<bool> wakeable() async => true;
  @override
  Future<WakeTokens?> tokens() async => null;
  @override
  Future<String?> loadRegistration() async =>
      WakeRegistration(service: _service, handle: 'phone', secret: 's')
          .toJson();
  @override
  Future<void> saveRegistration(String registration) async {}
  @override
  Future<void> savePreviews(String chats) async {}
}

void main() {
  late _Runtime runtime;

  setUpAll(() => RustLib.initMock(api: runtime = _Runtime()));

  setUp(() {
    runtime
      ..secret = 'secret-1'
      ..previewsFailure = null
      ..takeFailure = null
      ..rotations.clear()
      ..rotated.clear()
      ..notes.clear();
  });

  /// What `client` was asked for in the first 10 s of a process whose
  /// providers `read` starts.
  List<String> firstTick(void Function(ProviderContainer) read) {
    final client = _Client();
    fakeAsync((clock) {
      final container = ProviderContainer(overrides: [
        wakeServiceProvider.overrideWithValue(_service),
        wakeClientProvider.overrideWithValue(client),
        wakeSenderProvider.overrideWith(startWakeSender),
        wakeDeviceProvider.overrideWithValue(_Phone()),
        notificationsReadyProvider.overrideWith((ref) async => true),
      ]);
      read(container);
      clock.elapse(requestWakeInterval);
      container.dispose();
    });
    return client.calls;
  }

  test('a device with a wake service rotates replaced request handles', () {
    runtime.rotations.add(const WakeRotation(from: 'old', to: 'new'));

    final calls = firstTick((container) => container.read(wakeSenderProvider));

    expect(calls, ['rotate old new']);
    expect(runtime.rotated, ['old']);
  });

  test('an Android phone joins its address request handle', () {
    final calls =
        firstTick((container) => container.read(wakeRegistrationProvider));

    expect(calls, ['join phone secret-1']);
    expect(runtime.notes, ['no push token yet']);
  });

  // A failing sync is retried on the next tick; the field log says which
  // one failed, without its message, as registration problems do.
  test('failed preview and sending syncs reach the field log', () {
    runtime
      ..previewsFailure = StateError('keychain')
      ..takeFailure = ArgumentError('runtime');

    firstTick((container) {
      container.read(wakeSenderProvider);
      container.read(wakeRegistrationProvider);
    });

    expect(
        runtime.notes,
        containsAll([
          'wake previews failed: StateError',
          'wake sending failed: ArgumentError',
        ]));
  });

  test('an iPhone joins no request handle', () {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);

    final calls =
        firstTick((container) => container.read(wakeRegistrationProvider));

    expect(calls, isEmpty);
  });
}
