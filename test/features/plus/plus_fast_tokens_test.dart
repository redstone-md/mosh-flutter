import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/plus/plus_commands.dart';
import 'package:mosh/src/features/plus/plus_fast_tokens.dart';

/// mosh-core's wallet as a refill sees it.
class _Wallet extends PlusCommands {
  _Wallet(this.held);

  int held;
  final prepared = <(String, int)>[];
  final completed = <String>[];

  @override
  Future<int> fastTokenStock() async => held;

  @override
  Future<String> prepareFastTokens(String key, int count) async {
    prepared.add((key, count));
    return 'request-${prepared.length}';
  }

  @override
  Future<int> completeFastTokens(String key, String answer) async {
    completed.add(answer);
    return held += FastTokenRefill.batch;
  }
}

void main() {
  late _Wallet wallet;
  late List<String> posted;
  late String? answer;
  late DateTime now;

  const delay = Duration(minutes: 3);

  FastTokenRefill refill() => FastTokenRefill(
      key: 'pinned',
      commands: wallet,
      now: () => now,
      delay: () => delay,
      post: (request) async {
        posted.add(request);
        return answer;
      });

  setUp(() {
    posted = [];
    answer = 'signed';
    now = DateTime.utc(2026, 12, 5);
  });

  test('a low stock is topped up with one batch once its delay passed',
      () async {
    wallet = _Wallet(FastTokenRefill.low - 1);
    final tokens = refill();

    await tokens.topUp();
    now = now.add(delay - const Duration(seconds: 1));
    await tokens.topUp();
    expect(posted, isEmpty, reason: 'not right after the stock ran low');

    now = now.add(const Duration(seconds: 1));
    await tokens.topUp();
    await tokens.topUp();
    expect(wallet.prepared, [('pinned', FastTokenRefill.batch)]);
    expect(posted, ['request-1']);
    expect(wallet.completed, ['signed']);
  });

  test('a stocked device asks for nothing', () async {
    wallet = _Wallet(FastTokenRefill.low);

    await refill().topUp();

    expect(posted, isEmpty);
  });

  test('a refused refill waits before asking again', () async {
    wallet = _Wallet(0);
    answer = null;
    final tokens = refill();

    await tokens.topUp();
    now = now.add(delay);
    await tokens.topUp();
    now = now.add(FastTokenRefill.retryAfter - const Duration(seconds: 1));
    await tokens.topUp();
    expect(posted, hasLength(1), reason: 'the issuer is not asked every poll');

    now = now.add(const Duration(seconds: 1));
    answer = 'signed';
    await tokens.topUp();
    expect(posted, hasLength(2));
    expect(wallet.completed, ['signed']);
  });

  test('a build pins its fast relay authority, and without one pins none',
      () async {
    final pinned = <String>[];
    Future<void> pin({required String keyB64}) async => pinned.add(keyB64);

    await pinFastRelayAuthority(authority: '', pin: pin);
    await pinFastRelayAuthority(authority: 'key', pin: pin);

    expect(pinned, ['key']);
  });

  test('a key mosh-core refuses leaves fast relays off, not the launch',
      () async {
    Future<void> refuse({required String keyB64}) async =>
        throw 'invalid fast relay authority';

    await expectLater(
        pinFastRelayAuthority(authority: 'bad', pin: refuse), completes);
  });
}
