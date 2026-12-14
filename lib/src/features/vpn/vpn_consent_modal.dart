import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'network_choice_provider.dart';
import 'vpn_consent_error.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_spinner.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;
import 'package:mosh/src/features/shared/inline_error.dart';
import 'package:mosh/src/features/shared/mosh_dialog.dart';
import 'package:mosh/src/features/shared/mosh_dialog_motion.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/vpn/bypass_adapter.dart';
import 'package:mosh/src/gateway/bridge_facade.dart' show BridgeFacade;
import 'package:mosh/src/features/diagnostics/app_log.dart';

/// The two phases the modal cycles through.
enum VpnConsentPhase { asking, saving }

/// The VPN-bypass consent modal.
///
/// Renders a scrim + dialog when it should ask, `SizedBox.shrink()`
/// otherwise. The host places it in a `Stack` overlay.
class VpnConsentModal extends ConsumerStatefulWidget {
  const VpnConsentModal({
    super.key,
    required this.bridge,
    required this.l,
    required this.onAccept,
    this.appliesLive = false,
  });

  /// The bridge facade (getVpnBypassConsent/detectVpn/listInterfaces/
  /// setVpnBypassConsent). Injected so tests can pass a scripted double.
  final BridgeFacade bridge;

  /// Localizations (vpnConsentTitle / vpnConsentBody / vpnConsentCaveat /
  /// vpnConsentDecline / vpnConsentAccept / vpnConsentAcceptSaving /
  /// vpnConsentErrorFallback).
  final AppLocalizations l;

  /// Invoked after `setVpnBypassConsent(adapter)` succeeds, to relaunch
  /// the app. Production wires the Windows-only desktop relauncher;
  /// unsupported platforms use a safe no-op. Failures are caught and
  /// shown by the modal.
  final Future<void> Function() onAccept;

  /// True where the running node takes the answer without a restart. The
  /// prompt then closes once the answer is saved, and says nothing of one.
  final bool appliesLive;

  @override
  ConsumerState<VpnConsentModal> createState() => _VpnConsentModalState();
}

class _VpnConsentModalState extends ConsumerState<VpnConsentModal> {
  // Null = still loading the network state; '' = decided not to ask;
  // non-empty = the adapter to suggest.
  String? _adapter;
  bool _loading = true;
  VpnConsentPhase _phase = VpnConsentPhase.asking;
  String? _error;
  bool _retryRestart = false;

  @override
  void initState() {
    super.initState();
    _loadNetworkState();
  }

  // Fetch consent + detectVpn + listInterfaces, then only ask when the
  // tunnel owns the default route and consent is unset. A network
  // inventory we cannot read is not grounds for a blocking modal.
  Future<void> _loadNetworkState() async {
    String? adapter = '';
    try {
      final (saved, vpnOwnsDefaultRoute) = await ref
          .read(networkChoiceProvider(widget.bridge).notifier)
          .readPrompt();
      adapter = consentPromptAdapter(
        savedAdapter: saved.adapter,
        interfaces: saved.interfaces,
        vpnOwnsDefaultRoute: vpnOwnsDefaultRoute,
      );
    } catch (_) {
      // A network inventory we cannot read is not grounds for a blocking
      // modal; the app opens and advanced settings still work.
      adapter = '';
    }
    if (!mounted) return;
    setState(() {
      _adapter = adapter;
      _loading = false;
    });
  }

  Future<void> _accept() async {
    setState(() {
      _phase = VpnConsentPhase.saving;
      _error = null;
    });
    try {
      await ref.read(networkChoiceProvider(widget.bridge).notifier).apply(
          _adapter,
          restart: widget.appliesLive ? () async {} : widget.onAccept);
      // onAccept relaunches; if it returns (test), stay saving so the
      // dialog does not flicker back to asking. A live host has nothing to
      // wait for: the saved answer hides the prompt.
      // The question is answered for this launch: turning the bypass off
      // in Settings later must not bring it back.
      if (widget.appliesLive && mounted) {
        setState(() {
          _phase = VpnConsentPhase.asking;
          _adapter = '';
        });
      }
    } catch (err) {
      appLogFailure(
          'VPN consent not applied'
          '${err is NetworkChoiceError ? ' (${err.kind.name})' : ''}',
          err);
      if (!mounted) return;
      setState(() {
        _phase = VpnConsentPhase.asking;
        _retryRestart = err is NetworkChoiceError &&
            err.kind == NetworkChoiceFailure.restart;
        _error = vpnConsentErrorText(err, widget.l);
      });
    }
  }

  Future<void> _decline() async {
    if (_phase == VpnConsentPhase.saving ||
        ref.read(networkChoiceProvider(widget.bridge)).busy) {
      return;
    }
    setState(() => _phase = VpnConsentPhase.saving);
    try {
      await ref.read(networkChoiceProvider(widget.bridge).notifier).clear();
    } catch (_) {
      // A failed decline clear is not fatal; the modal still hides.
    }
    if (!mounted) return;
    setState(() => _adapter = '');
  }

  bool get _shouldAsk {
    final a = _adapter;
    return !_loading && a != null && a.isNotEmpty;
  }

  @override
  Widget build(BuildContext context) {
    final choice = ref.watch(networkChoiceProvider(widget.bridge));
    final visible = _shouldAsk &&
        !(choice.savedAdapter != null &&
            _phase == VpnConsentPhase.asking &&
            !_retryRestart);
    final reduced = MediaQuery.disableAnimationsOf(context);
    return AnimatedSwitcher(
      duration: reduced ? Duration.zero : MoshDialogMotion.openDuration,
      reverseDuration: reduced ? Duration.zero : MoshDialogMotion.closeDuration,
      switchInCurve: MoshDialogMotion.curve,
      switchOutCurve: MoshDialogMotion.curve.flipped,
      transitionBuilder: _transition,
      child: visible
          ? _dialog(choice.busy)
          : const SizedBox.shrink(key: ValueKey('vpn-hidden')),
    );
  }

  Widget _transition(Widget child, Animation<double> animation) {
    if (child is SizedBox) return child;
    return Stack(children: [
      FadeTransition(
        opacity: animation,
        child: ModalBarrier(
          color: MoshColors.of(context).scrim,
          dismissible: true,
          onDismiss: _decline,
          semanticsLabel: widget.l.dialogCancel,
        ),
      ),
      MoshDialogTransition(animation: animation, child: child),
    ]);
  }

  Widget _dialog(bool busy) {
    final l = widget.l;
    final saving = _phase == VpnConsentPhase.saving || busy;
    return MoshDialog(
      key: const ValueKey('vpn-consent'),
      title: l.vpnConsentTitle,
      closeLabel: l.dialogCancel,
      onCancel: _decline,
      canCancel: !saving,
      stackOnPhone: true,
      content: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        spacing: MoshSpace.s4,
        children: [
          Text(widget.appliesLive
              ? l.vpnConsentBodyLive
              : l.vpnConsentBody(_adapter!)),
          Text(
              widget.appliesLive ? l.vpnConsentCaveatLive : l.vpnConsentCaveat),
          if (_error != null) InlineError(message: _error),
        ],
      ),
      actions: [
        TextButton(
          onPressed: saving ? null : _decline,
          child: Text(l.vpnConsentDecline),
        ),
        // While the answer is saved the button keeps its colours and spins.
        MoshLoading(
          loading: saving,
          child: FilledButton.icon(
            onPressed: _accept,
            icon: saving ? const MoshSpinner() : null,
            label: Text(!saving
                ? l.vpnConsentAccept
                : widget.appliesLive
                    ? l.bindAdapterSaving
                    : l.vpnConsentAcceptSaving),
          ),
        ),
      ],
    );
  }
}
