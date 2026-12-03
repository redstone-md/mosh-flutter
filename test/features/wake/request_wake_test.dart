import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/wake/request_wake.dart';
import 'package:mosh/src/features/wake/wake_client.dart';
import 'package:mosh/src/features/wake/wake_sender.dart';
import 'package:mosh/src/rust/conversation/wake.dart';

import 'wake_service_stub.dart';

void main() {
  late WakeServiceStub service;
  late WakeClient client;
  String? secret;
  String? stored;
  late List<String> pending;
  late List<String> revoked;

  setUp(() async {
    service = await WakeServiceStub.start();
    client = WakeClient();
    secret = 'secret-1';
    stored = null;
    pending = [];
    revoked = [];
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
      );

  RequestWakeRevoker revoker() => RequestWakeRevoker(
        service: service.uri,
        client: client,
        revocations: () async => List.of(pending),
        revoked: (done) async {
          revoked.add(done);
          pending.remove(done);
        },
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

  test(
      'a phone leaves once its account has no address, and a failure is retried',
      () async {
    stored = registration('h');
    secret = null;
    service.statuses.addAll([502, 204]);
    final phone = join();

    await phone.sync();
    await phone.sync();
    await phone.sync();

    expect(calls(), [
      'DELETE /v1/devices/h/request',
      'DELETE /v1/devices/h/request',
    ]);
  });

  test('replaced addresses are revoked until the service takes each', () async {
    pending = ['old-1', 'old-2'];
    service.statuses.addAll([204, 502, 204]);
    final desktop = revoker();

    await desktop.sync();
    expect(revoked, ['old-1'], reason: 'the second is kept for later');
    await desktop.sync();

    expect(revoked, ['old-1', 'old-2']);
    expect(calls(), List.filled(3, 'POST /v1/requests/revoke'));
    expect(service.requests.map((request) => request.$4['secret']),
        ['old-1', 'old-2', 'old-2']);
  });

  // The runtime paces request wakes; the service limits them per handle.
  test('a request wake names only its handle and is not tried again', () async {
    service.statuses.add(429);
    final handed = <String>[];
    var waiting = [
      WakeRequest(
          service: service.uri.toString(),
          handle: 'request-handle',
          chat: 'request-id',
          kind: WakeKind.request),
    ];
    final sender = WakeSender(
        take: () async {
          final due = waiting;
          waiting = [];
          return due;
        },
        forget: (handle) async => handed.add('forget $handle'),
        refused: (request) async => handed.add('refused ${request.chat}'),
        client: client);

    await sender.send();
    await sender.send();

    expect(service.requests.map((request) => request.$4), [
      {'handle': 'request-handle', 'kind': 'request'},
    ]);
    expect(handed, isEmpty);
  });
}
