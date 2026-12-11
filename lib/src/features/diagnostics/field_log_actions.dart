import 'package:flutter/material.dart';

import 'field_log_button.dart';
import 'field_log_send_button.dart';

/// What the user can do with the field log: share it where they choose, or
/// send it to the developers.
class FieldLogActions extends StatelessWidget {
  const FieldLogActions({super.key});

  @override
  Widget build(BuildContext context) => const Wrap(
        crossAxisAlignment: WrapCrossAlignment.start,
        children: [FieldLogButton(), FieldLogSendButton()],
      );
}
