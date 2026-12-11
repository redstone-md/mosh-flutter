import 'dart:math';

import 'package:mosh/src/rust/api/plus.dart' as api;
import 'package:mosh/src/features/diagnostics/app_log.dart';

import 'plus_commands.dart';
import 'plus_config.dart';

/// Pins the build's fast relay authority before Moss starts, so calls pay
/// only relays it certified (MOSH-180). A build without one, or with one
/// that is no key, trusts none rather than failing to launch. [authority]
/// and [pin] default to the build's pin and mosh-core.
Future<void> pinFastRelayAuthority(
    {String? authority,
    Future<void> Function({required String keyB64}) pin =
        api.pinFastRelayAuthority}) async {
  try {
    final key = authority ?? PlusConfig.fromEnvironment().fastRelayAuthority;
    if (key.isEmpty) return;
    await pin(keyB64: key);
  } on Object catch (error) {
    appLog(AppLogLevel.warn, 'fast relays stay off: $error');
  }
}

/// Keeps a Mosh+ device stocked with fast-relay tokens (MOSH-180). A call
/// pays its relays from tokens fetched long before it, never at its start,
/// and a refill waits a random while after the stock ran low, so the issuer
/// cannot tie a fetch to the call that spent the tokens.
class FastTokenRefill {
  FastTokenRefill(
      {required this.key,
      required this.post,
      required this.commands,
      DateTime Function() now = DateTime.now,
      Duration Function()? delay})
      : _now = now,
        _delay = delay ?? _randomDelay;

  /// Below this many tokens the device asks for a batch.
  static const low = 8;
  static const batch = 24;

  /// How long a refill the issuer refused, or that failed, waits.
  static const retryAfter = Duration(minutes: 15);

  /// The longest a refill waits after the stock ran low.
  static const spread = Duration(minutes: 20);

  /// The pinned token issuer key.
  final String key;

  /// Posts a prepared request to the issuer through Tor; its answer, or
  /// null when refused or unreachable.
  final Future<String?> Function(String request) post;

  /// mosh-core, which keeps the tokens and their blinding secrets.
  final PlusCommands commands;
  final DateTime Function() _now;
  final Duration Function() _delay;

  /// The earliest the next refill may go out; null while none is due.
  DateTime? _due;

  /// Tops the stock up once it ran low and the refill's delay passed.
  Future<void> topUp() async {
    final now = _now();
    if (_due case final due? when now.isBefore(due)) return;
    if (await commands.fastTokenStock() >= low) {
      _due = null;
      return;
    }
    if (_due == null) {
      _due = now.add(_delay());
      return;
    }
    _due = now.add(retryAfter);
    final answer = await post(await commands.prepareFastTokens(key, batch));
    if (answer == null) return;
    await commands.completeFastTokens(key, answer);
    _due = null;
  }

  static Duration _randomDelay() =>
      Duration(seconds: Random.secure().nextInt(spread.inSeconds));
}
