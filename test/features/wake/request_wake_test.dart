import 'dart:async';

import 'package:fake_async/fake_async.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/wake/request_wake.dart';
import 'package:mosh/src/features/wake/wake_client.dart';
import 'package:mosh/src/features/wake/wake_sender.dart';
import 'package:mosh/src/rust/contact_address/wake_rotations.dart';
import 'package:mosh/src/rust/api/wake.dart';

import 'wake_service_stub.dart';

void main() {
  late WakeServiceStub service;
  late WakeClient client;
  String? secret;
  String? stored;
  late List<WakeRotation> pending;
  late List<WakeRotation> rotated;
  late List<String> notes;

  setUp(() async {
    service = await WakeServiceStub.start();
    client = WakeClient();
    secret = 'secret-1';
    stored = null;
    pending = [];
    rotated = [];
    notes = [];
    addTearDown(() async {
      client.close();
      await service.close();
    });
  });

  String registration(String handle) => WakeRegistration(
          service: service.uri, handle: handle, secret: 's-$handle')
      .toJson();

  RequestWakeJoin join() => RequestWakeJoin(
        service: service.uri,
        client: client,
        current: () async => secret,
        registration: () async => stored,
        note: (problem) async => notes.add(problem),
      );

  RequestWakeRotator rotator() => RequestWakeRotator(
        service: service.uri,
        client: client,
        rotations: () async => List.of(pending),
        rotated: (done) async {
          rotated.add(done);
          pending.remove(done);
        },
        note: (problem) async => notes.add(problem),
      );

  List<String> calls() =>
      [for (final (method, path, _, _) in service.requests) '$method $path'];

  test(
      'a phone joins its address once, and again after a reset or a new '
      'registration', () async {
    stored = registration('h');
    service.statuses.addAll([204, 204, 204]);
    final phone = join();

    await phone.sync();
    await phone.sync();
    secret = 'secret-2';
    await phone.sync();
    stored = registration('h2');
    await phone.sync();

    expect(calls(), [
      'PUT /v1/devices/h/request',
      'PUT /v1/devices/h/request',
      'PUT /v1/devices/h2/request',
    ]);
    expect(
        service.requests.map((request) => (request.$3, request.$4['secret'])), [
      ('Bearer s-h', 'secret-1'),
      ('Bearer s-h', 'secret-2'),
      ('Bearer s-h2', 'secret-2'),
    ]);
  });

  // Only a rotation at the service moves a phone off its handle; an empty
  // or failed read of the secret never does.
  test('a phone without an address here joins nothing and leaves nothing',
      () async {
    stored = registration('h');
    secret = null;
    final phone = join();

    await phone.sync();

    expect(service.requests, isEmpty);
  });

  test(
      'a runtime not ready yet leaves the phone where it is, and the join '
      'follows once it is', () async {
    stored = registration('h');
    var ready = false;
    service.statuses.add(204);
    final phone = RequestWakeJoin(
      service: service.uri,
      client: client,
      current: () async =>
          ready ? secret : throw StateError('the DM runtime has not started'),
      registration: () async => stored,
      note: (problem) async => notes.add(problem),
    );

    await expectLater(phone.sync(), throwsStateError);
    expect(service.requests, isEmpty);
    ready = true;
    await phone.sync();

    expect(calls(), ['PUT /v1/devices/h/request']);
  });

  test('a failed join is tried again', () async {
    stored = registration('h');
    service.statuses.addAll([502, 204]);
    final phone = join();

    await phone.sync();
    await phone.sync();
    await phone.sync();

    expect(calls(), List.filled(2, 'PUT /v1/devices/h/request'));
  });

  // A phone that has not synced a reset yet still holds the old secret;
  // the service moved it to the new handle already.
  test('a handle a reset retired is not joined, and the log says so once',
      () async {
    stored = registration('h');
    service.statuses.addAll([410, 410, 204]);
    final phone = join();

    await phone.sync();
    await phone.sync();
    secret = 'secret-2';
    await phone.sync();
    await phone.sync();

    expect(calls(), List.filled(3, 'PUT /v1/devices/h/request'));
    expect(notes, ['request handle retired by a reset']);
  });

  test('replaced addresses are rotated until the service takes each', () async {
    const first = WakeRotation(from: 'old-1', to: 'new');
    const second = WakeRotation(from: 'old-2', to: 'new');
    pending = [first, second];
    service.statuses.addAll([204, 502, 204]);
    final desktop = rotator();

    await desktop.sync();
    expect(rotated, [first], reason: 'the second is kept for later');
    await desktop.sync();

    expect(rotated, [first, second]);
    expect(calls(), List.filled(3, 'POST /v1/requests/rotate'));
    expect(service.requests.map((request) => request.$4), [
      {'from': 'old-1', 'to': 'new'},
      {'from': 'old-2', 'to': 'new'},
      {'from': 'old-2', 'to': 'new'},
    ]);
  });

  // The target was retired because this device has not merged its linked
  // devices' newer address yet; once it has, the target changes.
  test('a rotation onto a retired handle waits for the address to change',
      () async {
    const refused = WakeRotation(from: 'old', to: 'retired');
    const next = WakeRotation(from: 'old', to: 'current');
    pending = [refused];
    service.statuses.addAll([410, 204]);
    final desktop = rotator();

    await desktop.sync();
    await desktop.sync();
    expect(rotated, isEmpty);
    pending = [next];
    await desktop.sync();

    expect(rotated, [next]);
    expect(calls(), List.filled(2, 'POST /v1/requests/rotate'));
    expect(notes, ['request handle rotation refused: the address was reset']);
  });

  // The runtime paces request wakes; the service limits them per handle.
  test('a request wake names only its handle and is not tried again', () async {
    service.statuses.add(429);
    final handed = <String>[];
    var waiting = [
      WakeRequest(
          service: service.uri.toString(),
          handle: 'request-handle',
          kind: WakeKind.request),
    ];
    final sender = WakeSender(
        take: () async {
          final due = waiting;
          waiting = [];
          return due;
        },
        forget: (handle) async => handed.add('forget $handle'),
        refused: (chat, _) async => handed.add('refused $chat'),
        client: client);

    await sender.send();
    await sender.send();

    expect(service.requests.map((request) => request.$4), [
      {'handle': 'request-handle', 'kind': 'request'},
    ]);
    expect(handed, isEmpty);
  });

  // A sync slower than the interval must not overlap itself, and a failure
  // must neither stop the ticks nor pass unseen.
  test('a sync runs every interval, one at a time, and a failure is logged',
      () {
    fakeAsync((clock) {
      final runs = <Completer<void>>[];
      final failures = <Object>[];
      final timer = syncEvery(requestWakeInterval, () {
        final run = Completer<void>();
        runs.add(run);
        return run.future;
      }, failures.add);

      clock.elapse(requestWakeInterval * 2);
      expect(runs, hasLength(1), reason: 'the first run is still going');
      runs.single.completeError(StateError('the DM runtime has not started'));
      clock.flushMicrotasks();
      clock.elapse(requestWakeInterval);

      expect(failures, [isStateError]);
      expect(runs, hasLength(2));
      timer.cancel();
    });
  });
}
