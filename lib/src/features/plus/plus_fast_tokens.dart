import 'package:mosh/src/rust/api/plus.dart' as api;

/// What a refill asks of mosh-core, which keeps the tokens and their
/// blinding secrets.
class FastTokenCommands {
  const FastTokenCommands();

  Future<int> stock() => api.fastTokenStock();
  Future<String> prepare(String key, int count) =>
      api.prepareFastTokens(issuerKeyB64: key, count: count);
  Future<int> complete(String key, String answer) =>
      api.completeFastTokens(issuerKeyB64: key, responseJson: answer);
}

/// Keeps a Mosh+ device stocked with fast-relay tokens (MOSH-180). A call
/// pays its relays from tokens fetched long before it, never at its start,
/// so the issuer cannot tie a fetch to the call that spends it.
class FastTokenRefill {
  FastTokenRefill(
      {required this.key,
      required this.post,
      this.commands = const FastTokenCommands(),
      DateTime Function() now = DateTime.now})
      : _now = now;

  /// Below this many tokens the device asks for a batch.
  static const low = 8;
  static const batch = 24;

  /// How long a refill the issuer refused, or that failed, waits.
  static const retryAfter = Duration(minutes: 15);

  /// The pinned token issuer key.
  final String key;

  /// Posts a prepared request to the issuer through Tor; its answer, or
  /// null when refused or unreachable.
  final Future<String?> Function(String request) post;
  final FastTokenCommands commands;
  final DateTime Function() _now;
  DateTime? _quietUntil;

  /// Tops the stock up when it ran low.
  Future<void> topUp() async {
    final now = _now();
    if (_quietUntil case final until? when now.isBefore(until)) return;
    if (await commands.stock() >= low) return;
    _quietUntil = now.add(retryAfter);
    final answer = await post(await commands.prepare(key, batch));
    if (answer == null) return;
    await commands.complete(key, answer);
    _quietUntil = null;
  }
}
