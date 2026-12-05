import 'dart:convert';
import 'dart:io';

import 'package:mosh/src/rust/contact_address/wake_rotations.dart';
import 'package:mosh/src/rust/api/wake.dart';

/// The push address a phone registers: an iPhone's APNs tokens, or an
/// Android phone's Firebase installation id (mosh-wake/README.md).
sealed class WakeTokens {
  const WakeTokens();

  factory WakeTokens.fromJson(Map<String, dynamic> json) =>
      switch (json['fcm']) {
        final String installation => FcmWakeTokens(installation),
        _ => AppleWakeTokens.fromJson(json),
      };

  Map<String, dynamic> toJson();
}

/// `voip` rings a call through PushKit, `apns` shows message alerts.
/// `environment` is APNs's: `sandbox` for Xcode builds, `production` for
/// TestFlight and the App Store.
final class AppleWakeTokens extends WakeTokens {
  const AppleWakeTokens({this.voip, this.apns, required this.environment});

  factory AppleWakeTokens.fromJson(Map<String, dynamic> json) =>
      AppleWakeTokens(
          voip: json['voip'] as String?,
          apns: json['apns'] as String?,
          environment: json['environment'] as String);

  final String? voip;
  final String? apns;
  final String environment;

  @override
  Map<String, dynamic> toJson() => {
        if (voip != null) 'voip': voip,
        if (apns != null) 'apns': apns,
        'environment': environment,
      };
}

/// One Firebase installation id carries both calls and messages.
final class FcmWakeTokens extends WakeTokens {
  const FcmWakeTokens(this.installation);

  final String installation;

  @override
  Map<String, dynamic> toJson() => {'fcm': installation};
}

/// This device's entry at a wake service: contacts get `handle`; `secret`
/// stays on the device and is what updates the entry.
final class WakeRegistration {
  const WakeRegistration({
    required this.service,
    required this.handle,
    required this.secret,
  });

  final Uri service;
  final String handle;
  final String secret;

  /// A stored registration, or null when there is none or it does not read.
  static WakeRegistration? tryParse(String? stored) {
    if (stored == null) return null;
    try {
      final json = jsonDecode(stored) as Map<String, dynamic>;
      return WakeRegistration(
          service: Uri.parse(json['service'] as String),
          handle: json['handle'] as String,
          secret: json['secret'] as String);
    } on Object {
      return null;
    }
  }

  String toJson() => jsonEncode({
        'service': service.toString(),
        'handle': handle,
        'secret': secret,
      });
}

/// How a wake went: `forgotten` means the service has nothing to wake for
/// that kind, an unknown handle or a phone without the token for it; only a
/// call's drops the handle, as texts need the alert token a phone may lack.
enum WakeOutcome { sent, forgotten, refused }

/// How a request handle call went: `retired` means the handle it names
/// was retired by a reset and admits no phone (mosh-wake/README.md,
/// "Request wakes").
enum RequestOutcome { accepted, retired, failed }

const _timeout = Duration(seconds: 10);

/// Opens a loopback tunnel through Tor to the build's wake service and
/// gives its port (`wake_tunnel` in mosh-core/src/api/wake.rs).
typedef WakeTunnel = Future<int> Function();

/// Whether "always anonymous" is on (`always_anonymous` in
/// mosh-core/src/api/anonymity.rs).
typedef AlwaysAnonymous = Future<bool> Function();

/// The wake service's HTTP API (mosh-wake/README.md). Under "always
/// anonymous" every call goes through Tor, so the service never sees this
/// device's address; otherwise only anonymous wakes and token refills do.
class WakeClient {
  WakeClient(
      {required AlwaysAnonymous alwaysAnonymous,
      WakeTunnel tunnel = wakeTunnel})
      : _alwaysAnonymous = alwaysAnonymous,
        _tunnel = tunnel;

  final HttpClient _client = HttpClient()..connectionTimeout = _timeout;
  final AlwaysAnonymous _alwaysAnonymous;
  final WakeTunnel _tunnel;

  Future<WakeRegistration> register(Uri service, WakeTokens tokens) async {
    final (status, body) =
        await _call('POST', _at(service, 'v1/devices'), tokens.toJson());
    if (status != HttpStatus.created) {
      throw HttpException('wake registration refused: $status');
    }
    final json = jsonDecode(body) as Map<String, dynamic>;
    return WakeRegistration(
        service: service,
        handle: json['handle'] as String,
        secret: json['secret'] as String);
  }

  /// Replaces the tokens of `registration`; false when the service no longer
  /// has it, so the device registers anew.
  Future<bool> update(WakeRegistration registration, WakeTokens tokens) async {
    final (status, _) = await _call(
        'PUT', _device(registration), tokens.toJson(),
        secret: registration.secret);
    if (status == HttpStatus.unauthorized) return false;
    if (status != HttpStatus.noContent) {
      throw HttpException('wake update refused: $status');
    }
    return true;
  }

  /// Puts `registration`'s phone under the request handle of `secret`
  /// (mosh-wake/README.md, "Request wakes").
  Future<RequestOutcome> joinRequest(
          WakeRegistration registration, String secret) async =>
      _outcome(await _status(
          'PUT', _device(registration, '/request'), {'secret': secret},
          secret: registration.secret));

  /// Moves the phones under the request handle of `rotation.from` to that
  /// of `rotation.to`; `retired` when `to` was retired into a handle other
  /// than `from`'s, which moves none.
  Future<RequestOutcome> rotateRequest(
          Uri service, WakeRotation rotation) async =>
      _outcome(await _status('POST', _at(service, 'v1/requests/rotate'),
          {'from': rotation.from, 'to': rotation.to}));

  static RequestOutcome _outcome(int? status) => switch (status) {
        HttpStatus.noContent => RequestOutcome.accepted,
        HttpStatus.gone => RequestOutcome.retired,
        _ => RequestOutcome.failed,
      };

  /// An unreachable service is like a busy one: the sender tries again with
  /// the next call or the next queued text. An anonymous wake goes only
  /// through Tor, so the service never sees this device's address.
  Future<WakeOutcome> wake(WakeRequest request) async {
    final uri = _at(Uri.parse(request.service), 'v1/wake');
    final body = {
      'handle': request.handle,
      'kind': request.kind.name,
      if (request.callId case final call?) 'call': call,
      if (request.preview case final preview?) 'preview': preview,
    };
    return switch (request.anonymous
        ? (await _throughTor('POST', uri, body))?.$1
        : await _status('POST', uri, body)) {
      HttpStatus.accepted => WakeOutcome.sent,
      HttpStatus.notFound => WakeOutcome.forgotten,
      _ => WakeOutcome.refused,
    };
  }

  /// A Mosh+ device's refill of fast-relay tokens (MOSH-180): the request
  /// mosh-core prepared, posted only through Tor so the issuer never sees
  /// this device's address. The issuer's answer, or null when it refused
  /// or could not be reached.
  Future<String?> fastTokens(Uri service, String request) async =>
      switch (await _throughTor('POST', _at(service, 'v1/fast-tokens'),
          jsonDecode(request) as Object)) {
        (HttpStatus.ok, final answer) => answer,
        _ => null,
      };

  /// A client of its own whose only way out is the tunnel: without one the
  /// request is refused, never sent directly.
  Future<(int, String)?> _throughTor(String method, Uri uri, Object body,
      {String? secret}) async {
    final client = HttpClient()..connectionTimeout = _timeout;
    try {
      final port = await _tunnel();
      client.findProxy = (_) => 'PROXY 127.0.0.1:$port';
      return await _request(method, uri, body, secret: secret, client: client);
    } on Object {
      return null;
    } finally {
      client.close(force: true);
    }
  }

  /// A registration call: through Tor under "always anonymous", where no
  /// tunnel means no call at all, and directly otherwise.
  Future<(int, String)> _call(String method, Uri uri, Object body,
      {String? secret}) async {
    if (!await _alwaysAnonymous()) {
      return _request(method, uri, body, secret: secret);
    }
    return await _throughTor(method, uri, body, secret: secret) ??
        (throw const HttpException('wake service unreachable without Tor'));
  }

  void close() => _client.close(force: true);

  /// The registration's device resource, or `rest` under it.
  Uri _device(WakeRegistration registration, [String rest = '']) => _at(
      registration.service,
      'v1/devices/${Uri.encodeComponent(registration.handle)}$rest');

  /// `path` under the service's own path, so a service behind a proxy
  /// prefix keeps it.
  static Uri _at(Uri service, String path) {
    final base = service.path.endsWith('/') ? service.path : '${service.path}/';
    return service.replace(path: '$base$path');
  }

  /// The answer's status, or null when the service could not be reached.
  Future<int?> _status(String method, Uri uri, Object body,
      {String? secret}) async {
    try {
      return (await _call(method, uri, body, secret: secret)).$1;
    } on Object {
      return null;
    }
  }

  Future<(int, String)> _request(String method, Uri uri, Object body,
      {String? secret, HttpClient? client}) async {
    final request =
        await (client ?? _client).openUrl(method, uri).timeout(_timeout);
    request.followRedirects = false;
    if (secret != null) {
      request.headers.set(HttpHeaders.authorizationHeader, 'Bearer $secret');
    }
    request.headers.contentType = ContentType.json;
    request.write(jsonEncode(body));
    final response = await request.close().timeout(_timeout);
    // A body that stalls cancels the response, freeing its socket.
    final text = await utf8.decoder.bind(response.timeout(_timeout)).join();
    return (response.statusCode, text);
  }
}
