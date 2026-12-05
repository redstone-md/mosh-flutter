import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/wake/wake_client.dart';
import 'package:mosh/src/rust/api/wake.dart';
import 'package:mosh/src/rust/contact_address/wake_rotations.dart';

import 'wake_service_stub.dart';

void main() {
  late WakeServiceStub service;
  late WakeClient client;
  const tokens =
      AppleWakeTokens(voip: 'aa', apns: 'bb', environment: 'sandbox');

  setUp(() async {
    service = await WakeServiceStub.start();
    client = WakeClient(alwaysAnonymous: () async => false);
    addTearDown(() async {
      client.close();
      await service.close();
    });
  });

  test('a registration keeps the secret and sends only the tokens', () async {
    service.statuses.add(201);

    final registration = await client.register(service.uri, tokens);

    expect(registration.handle, 'h');
    expect(registration.secret, 's');
    final (method, path, authorization, body) = service.requests.single;
    expect((method, path, authorization), ('POST', '/v1/devices', null));
    expect(body, {'voip': 'aa', 'apns': 'bb', 'environment': 'sandbox'});
  });

  test('an update the service refuses reports the registration lost', () async {
    service.statuses.addAll([204, 401]);
    final registration =
        WakeRegistration(service: service.uri, handle: 'h', secret: 's');

    expect(await client.update(registration, tokens), isTrue);
    expect(await client.update(registration, tokens), isFalse);
    expect(service.requests.first.$1, 'PUT');
    expect(service.requests.first.$2, '/v1/devices/h');
    expect(service.requests.first.$3, 'Bearer s');
  });

  test(
      'a wake names the call or carries the sealed texts, and an unknown '
      'handle reads as forgotten', () async {
    service.statuses.addAll([202, 202, 404, 429]);
    WakeRequest wake(String? call, {String? preview}) => WakeRequest(
        anonymous: false,
        service: service.uri.toString(),
        handle: 'h',
        chat: 'c',
        kind: call == null ? WakeKind.message : WakeKind.call,
        callId: call,
        preview: preview);

    expect(await client.wake(wake('call-1')), WakeOutcome.sent);
    expect(await client.wake(wake(null, preview: 'sealed')), WakeOutcome.sent);
    expect(await client.wake(wake(null)), WakeOutcome.forgotten);
    expect(await client.wake(wake(null)), WakeOutcome.refused);
    expect(service.requests.map((request) => request.$4), [
      {'handle': 'h', 'kind': 'call', 'call': 'call-1'},
      {'handle': 'h', 'kind': 'message', 'preview': 'sealed'},
      {'handle': 'h', 'kind': 'message'},
      {'handle': 'h', 'kind': 'message'},
    ]);
  });

  test('a service behind a path prefix keeps it', () async {
    service.statuses.add(202);
    final prefixed = service.uri.replace(path: '/wake');

    await client.wake(WakeRequest(
        anonymous: false,
        service: prefixed.toString(),
        handle: 'h',
        chat: 'c',
        kind: WakeKind.message));

    expect(service.requests.single.$2, '/wake/v1/wake');
  });

  test('an unreachable service is a refusal, not an error', () async {
    final address = service.uri;
    await service.close();

    final outcome = await client.wake(WakeRequest(
        anonymous: false,
        service: address.toString(),
        handle: 'h',
        chat: 'c',
        kind: WakeKind.message));

    expect(outcome, WakeOutcome.refused);
  });

  // MOSH-177: the wake service must not learn who asks for an anonymous
  // wake. The tunnel stands in for Tor; the service itself is reachable
  // directly, so any leak would land on it.
  group('an anonymous wake', () {
    late WakeServiceStub tor;
    late int tunnels;
    late bool tunnelUp;

    WakeRequest wake({required bool anonymous}) => WakeRequest(
        service: service.uri.toString(),
        handle: 'h',
        kind: WakeKind.request,
        anonymous: anonymous);

    setUp(() async {
      tor = await WakeServiceStub.start();
      addTearDown(tor.close);
      tunnels = 0;
      tunnelUp = true;
      client.close();
      client = WakeClient(
          alwaysAnonymous: () async => false,
          tunnel: () async {
            tunnels++;
            if (!tunnelUp) throw StateError('tor is not running');
            return tor.server.port;
          });
    });

    test('goes through Tor and never to the service directly', () async {
      tor.statuses.add(202);

      expect(await client.wake(wake(anonymous: true)), WakeOutcome.sent);

      expect(tor.requests.single.$2, '/v1/wake');
      expect(tor.requests.single.$4, {'handle': 'h', 'kind': 'request'});
      expect(service.requests, isEmpty);
    });

    test('is refused without Tor rather than sent directly', () async {
      tunnelUp = false;
      service.statuses.add(202);

      expect(await client.wake(wake(anonymous: true)), WakeOutcome.refused);

      expect(service.requests, isEmpty);
    });

    test('is the only kind that asks for a tunnel', () async {
      service.statuses.add(202);

      expect(await client.wake(wake(anonymous: false)), WakeOutcome.sent);

      expect(tunnels, 0);
      expect(service.requests, hasLength(1));
    });

    // Under "always anonymous" the service learns this device's address from
    // no call at all: registering, updating, joining or rotating a request
    // handle go the way wakes do.
    test('under always anonymous every registration call goes through Tor',
        () async {
      client.close();
      client = WakeClient(
          tunnel: () async {
            tunnels++;
            if (!tunnelUp) throw StateError('tor is not running');
            return tor.server.port;
          },
          alwaysAnonymous: () async => true);
      tor.statuses.addAll([201, 204, 204, 204]);
      final registration = await client.register(service.uri, tokens);
      expect(await client.update(registration, tokens), isTrue);
      expect(await client.joinRequest(registration, 'secret'),
          RequestOutcome.accepted);
      expect(
          await client.rotateRequest(
              service.uri, const WakeRotation(from: 'a', to: 'b')),
          RequestOutcome.accepted);
      tunnelUp = false;
      await expectLater(
          client.update(registration, tokens), throwsA(isA<Object>()));

      expect(tor.requests.map((r) => (r.$1, r.$2, r.$3)), [
        ('POST', '/v1/devices', null),
        ('PUT', '/v1/devices/h', 'Bearer s'),
        ('PUT', '/v1/devices/h/request', 'Bearer s'),
        ('POST', '/v1/requests/rotate', null),
      ]);
      expect(service.requests, isEmpty);
    });

    // MOSH-180: the token issuer must not learn which device refills.
    test('a fast token refill goes only through Tor and reads the answer',
        () async {
      tor.statuses.addAll([200, 403]);
      tor.answered = {
        'responses': ['c2lnbmVk']
      };
      const request = '{"requests":["YmxpbmRlZA=="]}';

      expect(await client.fastTokens(service.uri, request),
          '{"responses":["c2lnbmVk"]}');
      expect(await client.fastTokens(service.uri, request), isNull,
          reason: 'a refused refill has no answer');
      tunnelUp = false;
      expect(await client.fastTokens(service.uri, request), isNull);

      expect(tor.requests, hasLength(2), reason: 'none without the tunnel');
      expect(tor.requests.map((r) => r.$2), everyElement('/v1/fast-tokens'));
      expect(
          tor.requests.map((r) => r.$4),
          everyElement({
            'requests': ['YmxpbmRlZA==']
          }));
      expect(service.requests, isEmpty);
    });
  });
}
