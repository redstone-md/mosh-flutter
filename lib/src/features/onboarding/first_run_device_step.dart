import 'package:flutter/material.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/features/shared/inline_error.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/device_link/device_link_provider.dart';
import 'package:mosh/src/features/device_link/device_link_state.dart';
import 'package:mosh/src/features/device_link/devices_settings_section.dart';

import 'first_run_profile.dart';
import 'first_run_provider.dart';
import 'setup_device_controls.dart';

class FirstRunDeviceStep extends ConsumerStatefulWidget {
  const FirstRunDeviceStep({super.key});
  @override
  ConsumerState<FirstRunDeviceStep> createState() => _FirstRunDeviceStepState();
}

class _FirstRunDeviceStepState extends ConsumerState<FirstRunDeviceStep> {
  String? _error;
  String? _notice;

  Future<void> _continue() async {
    if (ref.read(deviceLinkProvider).value?.busy ?? true) return;
    setState(() {
      _error = null;
      _notice = null;
    });
    try {
      final outcome =
          await ref.read(deviceLinkProvider.notifier).continueSetup(() async {
        if (!mounted) return;
        await ref
            .read(firstRunProfileProvider.notifier)
            .goTo(SetupStep.network);
      });
      if (mounted && outcome == DeviceLinkExit.linkApproved) {
        setState(() => _notice =
            AppLocalizations.of(context)!.firstRunLinkAlreadyApproved);
      }
    } catch (_) {
      if (mounted) {
        setState(
            () => _error = AppLocalizations.of(context)!.firstRunDeviceError);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final device = ref.watch(deviceLinkProvider);
    final controls = setupDeviceControls(device.value);
    final onContinue = controls.actionEnabled ? _continue : null;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      // The card that connects this device to an existing profile is open
      // from the start; going on without it is the button under it.
      if (device.isLoading)
        const Center(child: CircularProgressIndicator())
      else
        const DevicesSettingsSection(joiningOnly: true),
      const SizedBox(height: MoshSpace.s5),
      // One primary button moves on. While a link waits for its answer the
      // way on is to give it up, which is a text button: the card over it
      // holds what the step is about.
      switch (controls.action) {
        SetupDeviceAction.cancelLink => Center(
            child: TextButton(
                onPressed: onContinue, child: Text(l.firstRunCancelLink)),
          ),
        SetupDeviceAction.continueOn =>
          FilledButton(onPressed: onContinue, child: Text(l.firstRunContinue)),
        SetupDeviceAction.firstDevice => FilledButton(
            onPressed: onContinue, child: Text(l.firstRunFirstDevice)),
      },
      const SizedBox(height: MoshSpace.s5),
      Center(
        child: TextButton(
            onPressed: controls.backEnabled ? () => _back() : null,
            child: Text(l.firstRunBack)),
      ),
      if (_error != null) InlineError(message: _error),
      if (_notice != null) Semantics(liveRegion: true, child: Text(_notice!)),
    ]);
  }

  Future<void> _back() async {
    if (ref.read(deviceLinkProvider).value?.busy ?? true) return;
    try {
      await ref.read(deviceLinkProvider.notifier).backSetup(() async {
        if (!mounted) return;
        await ref.read(firstRunProfileProvider.notifier).goTo(SetupStep.name);
      });
    } catch (_) {
      if (mounted) {
        setState(
            () => _error = AppLocalizations.of(context)!.firstRunSaveError);
      }
    }
  }
}
