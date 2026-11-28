import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:mosh/src/app/mosh_field.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';

class DeviceLinkApprovalForm extends StatefulWidget {
  const DeviceLinkApprovalForm({
    super.key,
    required this.busy,
    required this.onApprove,
  });

  final bool busy;
  final ValueChanged<String> onApprove;

  @override
  State<DeviceLinkApprovalForm> createState() => _DeviceLinkApprovalFormState();
}

class _DeviceLinkApprovalFormState extends State<DeviceLinkApprovalForm> {
  final _code = TextEditingController();

  @override
  void dispose() {
    _code.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      MoshField(
        label: l.deviceLinkCodeLabel,
        child: TextField(
          controller: _code,
          maxLength: 12,
          // The new device shows the code in groups; the spaces between
          // them are not part of it.
          inputFormatters: [FilteringTextInputFormatter.deny(RegExp(r'\s'))],
          autocorrect: false,
          enableSuggestions: false,
          textCapitalization: TextCapitalization.characters,
          textInputAction: TextInputAction.done,
          onSubmitted: widget.busy ? null : widget.onApprove,
          decoration: InputDecoration(
            counterText: '',
            hintText: l.deviceLinkCodePlaceholder,
          ),
        ),
      ),
      const SizedBox(height: MoshSpace.s4),
      FilledButton(
        onPressed: widget.busy ? null : () => widget.onApprove(_code.text),
        child: Text(l.deviceLinkApprove),
      ),
    ]);
  }
}
