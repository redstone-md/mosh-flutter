import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_field.dart';
import 'package:mosh/src/features/shared/inline_error.dart';
import 'package:mosh/src/state/anonymity_providers.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

/// The Tor bridges the user pasted: lines from bridges.torproject.org, one
/// to a line. Saving replaces the saved ones and restarts a running Tor
/// through them; the line under the buttons says what is saved now.
class TorBridgesField extends ConsumerStatefulWidget {
  const TorBridgesField({super.key});

  @override
  ConsumerState<TorBridgesField> createState() => _TorBridgesFieldState();
}

final _refusedLine = RegExp(r'^line (\d+): (.*)$', dotAll: true);

class _TorBridgesFieldState extends ConsumerState<TorBridgesField> {
  final _lines = TextEditingController();

  /// The field scrolls its lines. Its place is kept apart from the card's
  /// fold, which keeps whether it is open under the same storage.
  final _scroll = PageStorageBucket();
  int? _saved;

  /// The transports this build can enter Tor through; Snowflake is not in
  /// every build. Empty until read, and the help then names none.
  List<String> _transports = const [];
  String? _error;
  bool _busy = true;

  @override
  void initState() {
    super.initState();
    _run(() => ref.read(bridgeFacadeProvider).torBridges());
    _nameTransports();
  }

  Future<void> _nameTransports() async {
    try {
      final names = await ref.read(bridgeFacadeProvider).torBridgeTransports();
      if (mounted) setState(() => _transports = names);
    } catch (_) {
      // The help stays without the names; a refused line still says why.
    }
  }

  @override
  void dispose() {
    _lines.dispose();
    super.dispose();
  }

  Future<void> _save(String pasted) async {
    await _run(
        () => ref.read(bridgeFacadeProvider).setTorBridges(pasted: pasted));
    // Tor restarted through the new bridges, or without any.
    if (mounted && _error == null) ref.invalidate(torStatusProvider);
  }

  /// Shows the lines [ask] gives as the saved ones, or why it gave none.
  Future<void> _run(Future<List<String>> Function() ask) async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final lines = await ask();
      if (!mounted) return;
      _lines.text = lines.join('\n');
      setState(() => _saved = lines.length);
    } catch (error) {
      if (!mounted) return;
      setState(() => _error = _words(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  String _words(Object error) {
    final l = AppLocalizations.of(context)!;
    final reason = error is String ? error : error.toString();
    final line = _refusedLine.firstMatch(reason);
    return line == null
        ? l.torBridgesFailed(reason)
        : l.torBridgesBadLine(int.parse(line[1]!), line[2]!);
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final text = Theme.of(context).textTheme.bodySmall;
    final saved = _saved;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Text(l.torBridgesHelp(_transports.join(', ')), style: text),
      const SizedBox(height: MoshSpace.s3),
      MoshField(
        label: l.torBridgesLabel,
        child: PageStorage(
            bucket: _scroll,
            child: TextField(
              controller: _lines,
              // A read or a save that is under way ends by writing the saved
              // lines here: nothing typed meanwhile is there to be lost.
              enabled: !_busy,
              minLines: 3,
              maxLines: 6,
              autocorrect: false,
              enableSuggestions: false,
              keyboardType: TextInputType.multiline,
              decoration: InputDecoration(hintText: l.torBridgesHint),
            )),
      ),
      const SizedBox(height: MoshSpace.s3),
      Wrap(spacing: MoshSpace.s2, runSpacing: MoshSpace.s2, children: [
        FilledButton(
          onPressed: _busy ? null : () => _save(_lines.text),
          child: Text(l.torBridgesSave),
        ),
        if (saved != null && saved > 0)
          OutlinedButton(
            onPressed: _busy ? null : () => _save(''),
            child: Text(l.torBridgesClear),
          ),
      ]),
      const SizedBox(height: MoshSpace.s2),
      if (_error case final error?)
        InlineError(message: error)
      else if (saved != null)
        // Announced when a save or a removal changes it.
        Semantics(
          liveRegion: true,
          child: Text(saved == 0 ? l.torBridgesOff : l.torBridgesSaved(saved),
              style: text),
        ),
    ]);
  }
}
