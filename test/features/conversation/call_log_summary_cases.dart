// What a call entry in a DM's feed says. The entry itself, its arrow and
// its handset, are in dm_message_row_call_event_cases.dart.
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/call_log_summary.dart';
import 'package:mosh/src/features/conversation/conversation_helpers.dart'
    show formatClock;
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart' show CallEvent;

final _l = lookupAppLocalizations(const Locale('en'));
final _sentAt = BigInt.from(1700000000000);

CallLogSummary _summary(String kind,
        {bool outgoing = false, int durationMs = 0, BigInt? sentAtMs}) =>
    CallLogSummary(
        CallEvent(kind: kind, durationMs: BigInt.from(durationMs), callId: 'c'),
        outgoing: outgoing,
        sentAtMs: sentAtMs,
        l: _l);

void main() {
  group('formatCallDuration', () {
    test('a call that never connected', () {
      expect(formatCallDuration(_l, BigInt.zero), '');
    });

    test('just under a second', () {
      expect(formatCallDuration(_l, BigInt.from(999)), '');
    });

    test('one second', () {
      expect(formatCallDuration(_l, BigInt.from(1000)), '1 s');
    });

    test('a minute and five seconds', () {
      expect(formatCallDuration(_l, BigInt.from(65000)), '1 min 5 s');
    });

    test('over an hour, still in minutes', () {
      expect(formatCallDuration(_l, BigInt.from(3661000)), '61 min 1 s');
    });
  });

  group('CallLogSummary', () {
    group('title', () {
      test('a missed incoming call', () {
        expect(_summary('missed').title, 'Missed call');
      });

      test('an outgoing call nobody answered', () {
        expect(_summary('missed', outgoing: true).title, 'No answer');
      });

      test('a call between incompatible versions', () {
        expect(_summary('update_required').title, 'Call failed: update Mosh');
      });

      test('a completed incoming call', () {
        expect(_summary('completed').title, 'Incoming call');
      });

      test('a completed outgoing call', () {
        expect(_summary('completed', outgoing: true).title, 'Outgoing call');
      });
    });

    group('notConnected', () {
      test('a missed call', () {
        expect(_summary('missed').notConnected, isTrue);
      });

      test('a call between incompatible versions', () {
        expect(_summary('update_required').notConnected, isTrue);
      });

      test('a completed call', () {
        expect(_summary('completed').notConnected, isFalse);
      });
    });

    group('detail', () {
      // The time it rang is a local clock, so the test asks the formatter.
      // Its first use builds the pattern, which no single test should pay.
      setUpAll(() async {
        await initializeDateFormatting('en');
        formatClock(_sentAt, locale: 'en');
      });

      test('a call that rang and never connected', () {
        expect(_summary('missed', sentAtMs: _sentAt).detail,
            formatClock(_sentAt, locale: 'en'));
      });

      test('a call that rang and lasted a minute and five seconds', () {
        expect(
            _summary('completed', durationMs: 65000, sentAtMs: _sentAt).detail,
            '${formatClock(_sentAt, locale: 'en')}, 1 min 5 s');
      });

      test('a call with no time it rang', () {
        expect(_summary('completed', durationMs: 65000).detail, '1 min 5 s');
      });

      test('a call with neither a time nor a length', () {
        expect(_summary('missed').detail, '');
      });
    });
  });
}
