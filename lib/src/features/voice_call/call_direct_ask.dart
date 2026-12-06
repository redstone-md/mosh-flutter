import 'package:flutter/material.dart';
import 'package:mosh/l10n/app_localizations.dart';

/// The question an anonymous call asks over itself when its path through
/// Moss relays did not work (MOSH-179): go direct, which shows the other side
/// this device's IP, or end the call. It never goes direct by itself.
class CallDirectAsk extends StatelessWidget {
  const CallDirectAsk({super.key, required this.onDirect, required this.onEnd});

  final VoidCallback onDirect, onEnd;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    return Stack(fit: StackFit.expand, children: [
      const ModalBarrier(dismissible: false, color: Colors.black54),
      Center(
          child: AlertDialog(
        title: Text(l.callDirectTitle),
        content: Text(l.callDirectBody),
        actions: [
          TextButton(onPressed: onEnd, child: Text(l.callDirectDecline)),
          FilledButton(onPressed: onDirect, child: Text(l.callDirectAgree)),
        ],
      )),
    ]);
  }
}
