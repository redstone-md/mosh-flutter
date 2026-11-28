import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/shared/toasts/toaster.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_theme.dart';
import 'package:mosh/src/features/settings/settings_card.dart';
import 'package:mosh/src/rust/device_link/types.dart';

import 'device_link_approval_form.dart';
import 'device_link_copy.dart';
import 'device_link_qr.dart';
import 'device_link_steps.dart';

/// Displays runtime proof and progress; the controller owns protocol decisions.
class DeviceLinkFlow extends StatelessWidget {
  const DeviceLinkFlow({
    super.key,
    required this.snapshot,
    required this.role,
    required this.busy,
    required this.onApprove,
    required this.onCancel,
    this.importForm,
  });

  final DeviceLinkSnapshot snapshot;
  final DeviceLinkRole role;
  final bool busy;
  final ValueChanged<String> onApprove;

  /// The way out of the link. Null in setup before a link is read: the step
  /// has its own way on and back.
  final VoidCallback? onCancel;
  final Widget? importForm;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final joining = role == DeviceLinkRole.joining;
    return SettingsCard(
      icon: joining ? MoshIcons.qr : MoshIcons.devices,
      title: joining ? l.deviceLinkConnectThis : l.deviceLinkLinkOther,
      hint: importForm != null
          ? l.deviceLinkJoinHelp
          : deviceLinkPhase(l, snapshot.phase),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        const SizedBox(height: MoshSpace.s1),
        DeviceLinkSteps(role: role, phase: snapshot.phase),
        const SizedBox(height: MoshSpace.s4),
        ..._content(context, l),
        if (onCancel != null &&
            snapshot.phase != DeviceLinkPhase.delivering) ...[
          const SizedBox(height: MoshSpace.s4),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
                onPressed: busy ? null : onCancel,
                child: Text(l.deviceLinkDecline)),
          ),
        ],
      ]),
    );
  }

  List<Widget> _content(BuildContext context, AppLocalizations l) => [
        if (importForm != null) importForm!,
        if (snapshot.qrUri case final uri?) ..._qr(context, l, uri),
        if (snapshot.pendingDevice != null) ...[
          Text(snapshot.pendingDevice!.name,
              style: Theme.of(context).textTheme.titleSmall),
          const SizedBox(height: MoshSpace.s4),
        ],
        if (snapshot.confirmationCode case final code?) _CodePlate(code: code),
        if (snapshot.phase == DeviceLinkPhase.awaitingApproval)
          DeviceLinkApprovalForm(busy: busy, onApprove: onApprove),
        if (snapshot.phase == DeviceLinkPhase.connecting ||
            snapshot.phase == DeviceLinkPhase.delivering)
          const LinearProgressIndicator(),
      ];

  /// The QR with the way to copy its link under it, and how long it lasts.
  List<Widget> _qr(BuildContext context, AppLocalizations l, String uri) => [
        DeviceLinkQr(uri: uri, label: l.deviceLinkQrLabel),
        const SizedBox(height: MoshSpace.s2),
        Center(
          child: TextButton.icon(
            onPressed: () async {
              final toaster = context.toaster;
              await Clipboard.setData(ClipboardData(text: uri));
              toaster.show(l.messageCopied, kind: ToastKind.success);
            },
            icon: const Icon(MoshIcons.copy),
            label: Text(l.deviceLinkCopy),
          ),
        ),
        const SizedBox(height: MoshSpace.s4),
        Text(l.deviceLinkExpires, style: Theme.of(context).textTheme.bodySmall),
      ];
}

/// A plate set into the card to hold the code apart. The code is shown in
/// groups of four, which are easier to read across to the other device; the
/// approval form takes it with or without the spaces.
class _CodePlate extends StatelessWidget {
  const _CodePlate({required this.code});
  final String code;

  static final _group = RegExp(r'.{4}(?=.)');

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Container(
      padding: const EdgeInsets.all(MoshSpace.s4),
      decoration: BoxDecoration(
        color: MoshColors.of(context).surfaceContainer,
        borderRadius: const BorderRadius.all(Radius.circular(MoshRadius.small)),
      ),
      child: Column(children: [
        Text(AppLocalizations.of(context)!.deviceLinkConfirmationCode,
            style: text.labelMedium),
        const SizedBox(height: MoshSpace.s1),
        SelectableText(code.replaceAllMapped(_group, (match) => '${match[0]} '),
            textAlign: TextAlign.center,
            style: text.headlineMedium!
                .copyWith(fontFeatures: kLiveNumberFontFeatures)),
      ]),
    );
  }
}
