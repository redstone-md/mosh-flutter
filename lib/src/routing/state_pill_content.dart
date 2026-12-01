import 'package:flutter/painting.dart' show Color;

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;
import 'package:mosh/src/features/conversation/dm_state.dart';
import 'package:mosh/src/features/diagnostics/state_label.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart'
    show DmSessionState;

/// What the title bar's state pill shows for the open conversation: the raw
/// state its dot is coloured by and the localized label.
typedef StatePillContent = ({String state, String label});

/// A DM's pill. [state] is null while the DM's snapshot loads or once
/// reading it failed: the pill then says the state is unknown.
StatePillContent dmStatePill(AppLocalizations l, DmSessionState? state) =>
    state == null
        ? (state: 'unknown', label: l.diagPeerUnknown)
        : (state: dmPillState(state), label: dmStateLabel(l, state));

/// A group's pill. [state] is null while the group's snapshot loads or once
/// reading it failed: the pill then says the state is unknown.
StatePillContent groupStatePill(AppLocalizations l, String? state) =>
    state == null
        ? (state: 'unknown', label: l.diagPeerUnknown)
        : (state: state, label: stateLabel(l, state));

/// The colour of the pill's dot: green when `ready`, orange while `waiting`
/// and neutral in any other state.
Color statePillDot(MoshColors colors, String state) => switch (state) {
      'ready' => colors.success,
      'waiting' => colors.warning,
      _ => colors.outline,
    };
