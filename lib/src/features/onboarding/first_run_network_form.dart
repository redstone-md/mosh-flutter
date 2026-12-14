import 'package:flutter/material.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/features/shared/inline_error.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_field.dart';
import 'package:mosh/src/app/mosh_select.dart';
import 'package:mosh/src/app/mosh_theme.dart';
import 'package:mosh/src/features/shared/mosh_dialog.dart';
import 'package:mosh/src/features/shared/mosh_dialog_route.dart';
import 'package:mosh/src/features/vpn/bypass_adapter.dart';
import 'package:mosh/src/features/vpn/network_choice_apply.dart';
import 'package:mosh/src/features/vpn/network_choice_provider.dart';
import 'package:mosh/src/platform/desktop_app_relauncher.dart';
import 'package:mosh/src/state/gateway_provider.dart';

import 'first_run_network_provider.dart';
import 'first_run_profile.dart';
import 'first_run_provider.dart';

class FirstRunNetworkForm extends ConsumerStatefulWidget {
  const FirstRunNetworkForm({super.key, required this.network});
  final SetupNetwork network;

  @override
  ConsumerState<FirstRunNetworkForm> createState() =>
      _FirstRunNetworkFormState();
}

class _FirstRunNetworkFormState extends ConsumerState<FirstRunNetworkForm> {
  late String? _picked = widget.network.savedAdapter;
  bool _busy = false;
  String? _error;

  bool get _needsRestart => ref
      .read(networkChoiceProvider(ref.read(bridgeFacadeProvider)).notifier)
      .requiresRestart(_picked);

  bool get _saving =>
      _busy ||
      ref.read(networkChoiceProvider(ref.read(bridgeFacadeProvider))).busy;

  /// Whether this host follows the active network itself (iOS). There a
  /// named adapter is never honoured, so the choice is only on or off.
  bool get _live =>
      NetworkChoiceApply.of(DesktopAppRelauncherScope.of(context)).isLive;

  bool get _selectionAvailable =>
      _live ||
      _picked == null ||
      bypassCandidates(
        widget.network.interfaces,
      ).any((adapter) => adapter.name == _picked);

  Future<void> _finish() async {
    if (_saving || !_selectionAvailable) return;
    final setup = ref.read(firstRunProfileProvider.notifier);
    final relauncher = DesktopAppRelauncherScope.of(context);
    final live = _live;
    final navigator = Navigator.of(context, rootNavigator: true);
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await ref
          .read(networkChoiceProvider(ref.read(bridgeFacadeProvider)).notifier)
          .apply(
        _picked,
        complete: setup.finish,
        restart: () async {
          if (relauncher.supported) {
            await relauncher.relaunch();
          } else if (!live && navigator.mounted) {
            await _manualRestart(navigator.context);
          }
        },
      );
    } on NetworkChoiceError catch (error) {
      if (mounted) {
        final l = AppLocalizations.of(context)!;
        setState(
          () => _error = error.kind == NetworkChoiceFailure.restart
              ? l.firstRunRestartError
              : l.firstRunSaveError,
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _manualRestart(BuildContext restartContext) async {
    final l = AppLocalizations.of(restartContext)!;
    await showMoshDialog<void>(
      context: restartContext,
      builder: (context) => MoshDialog(
        title: l.firstRunRestartTitle,
        closeLabel: l.dialogClose,
        content: Text(l.firstRunManualRestart),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: Text(l.firstRunUnderstood),
          ),
        ],
      ),
    );
  }

  Future<void> _back() async {
    try {
      await ref.read(firstRunProfileProvider.notifier).goTo(SetupStep.device);
    } catch (_) {
      if (mounted) {
        setState(
          () => _error = AppLocalizations.of(context)!.firstRunSaveError,
        );
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final colors = MoshColors.of(context);
    ref.watch(networkChoiceProvider(ref.watch(bridgeFacadeProvider)));
    final l = AppLocalizations.of(context)!;
    final relauncher = DesktopAppRelauncherScope.of(context);
    final live = _live;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (widget.network.vpnDetected) ...[
          Text(
            l.firstRunVpnDetected,
            style: TextStyle(color: colors.warning),
          ),
          const SizedBox(height: MoshSpace.s4),
        ],
        MoshFieldLabel(l.firstRunNetworkAdapter, enabled: !_saving),
        live ? _livePicker(l) : _picker(l),
        const SizedBox(height: MoshSpace.s5),
        Text(
          _picked == null
              ? l.firstRunAutomaticHint
              : live
                  ? l.firstRunBypassHintLive
                  : l.firstRunBypassHint,
          style: Theme.of(
            context,
          ).textTheme.bodySmall?.copyWith(color: colors.onSurfaceVariant),
        ),
        if (_needsRestart && !live) ...[
          const SizedBox(height: MoshSpace.s3),
          Text(l.bindAdapterRestartNeeded),
        ],
        const SizedBox(height: MoshSpace.s5),
        FilledButton(
          onPressed: _saving || !_selectionAvailable ? null : _finish,
          child: Text(
            _saving
                ? l.firstRunSaving
                : _needsRestart && relauncher.supported
                    ? l.firstRunSaveRestart
                    : l.firstRunFinish,
          ),
        ),
        const SizedBox(height: MoshSpace.s5),
        Center(
          child: TextButton(
            onPressed: _saving ? null : _back,
            child: Text(l.firstRunBack),
          ),
        ),
        if (_error != null) InlineError(message: _error),
      ],
    );
  }

  Widget _picker(AppLocalizations l) {
    final candidates = bypassCandidates(widget.network.interfaces);
    final missing = _picked != null &&
        !candidates.any((adapter) => adapter.name == _picked);
    return MoshSelect<String?>(
      label: l.firstRunNetworkAdapter,
      value: _picked,
      options: [
        MoshSelectOption(null, l.firstRunAutomatic),
        for (final adapter in candidates)
          MoshSelectOption(adapter.name, adapterLabel(adapter)),
        if (missing)
          MoshSelectOption(
            _picked,
            l.firstRunAdapterUnavailable(_picked!),
            enabled: false,
          ),
      ],
      onChanged:
          _saving ? null : (adapter) => setState(() => _picked = adapter),
    );
  }

  /// The live host's choice: system routing or the bypass. The adapter saved
  /// with a yes only records the consent; the core picks the interface.
  Widget _livePicker(AppLocalizations l) {
    final adapter = defaultBypassAdapter(widget.network.interfaces);
    final offered = _picked != null || adapter.isNotEmpty;
    return MoshSelect<bool>(
      label: l.firstRunNetworkAdapter,
      value: _picked != null,
      options: [
        MoshSelectOption(false, l.firstRunAutomatic),
        if (offered) MoshSelectOption(true, l.firstRunBypassLive),
      ],
      onChanged: _saving
          ? null
          : (bypass) => setState(
                () => _picked =
                    bypass ? (adapter.isEmpty ? _picked : adapter) : null,
              ),
    );
  }
}
