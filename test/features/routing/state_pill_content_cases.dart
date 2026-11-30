import 'package:flutter/widgets.dart' show Locale;
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;
import 'package:mosh/src/routing/state_pill_content.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart'
    show DmSessionState;

final _l = lookupAppLocalizations(const Locale('en'));
const _colors = MoshColors.dark;

void main() {
  group('dmStatePill', () {
    test('a DM not read yet', () {
      expect(dmStatePill(_l, null), (state: 'unknown', label: 'unknown'));
    });

    test('a connected DM', () {
      expect(dmStatePill(_l, DmSessionState.connected),
          (state: 'ready', label: 'Connected'));
    });

    test('a DM waiting for its contact', () {
      expect(dmStatePill(_l, DmSessionState.pending),
          (state: 'waiting', label: 'Waiting for your contact'));
    });

    test('a DM whose contact is offline', () {
      expect(dmStatePill(_l, DmSessionState.handshaking),
          (state: 'waiting', label: 'Contact is offline'));
    });
  });

  group('groupStatePill', () {
    test('a group not read yet', () {
      expect(groupStatePill(_l, null), (state: 'unknown', label: 'unknown'));
    });

    test('a ready group', () {
      expect(groupStatePill(_l, 'ready'), (state: 'ready', label: 'Connected'));
    });

    test('a waiting group', () {
      expect(
          groupStatePill(_l, 'waiting'), (state: 'waiting', label: 'Waiting'));
    });

    test('a state with no label of its own', () {
      expect(groupStatePill(_l, 'rejoining'),
          (state: 'rejoining', label: 'rejoining'));
    });
  });

  group('statePillDot', () {
    test('ready', () {
      expect(statePillDot(_colors, 'ready'), _colors.success);
    });

    test('waiting', () {
      expect(statePillDot(_colors, 'waiting'), _colors.warning);
    });

    test('unknown', () {
      expect(statePillDot(_colors, 'unknown'), _colors.outline);
    });

    test('idle', () {
      expect(statePillDot(_colors, 'idle'), _colors.outline);
    });
  });
}
