import 'package:flutter/material.dart';
import 'package:mosh/src/features/crash_reporting/crash_reporting_toggle.dart';
import 'package:mosh/src/features/shared/read_receipts_toggle.dart';
import 'always_anonymous_toggle.dart';
import 'app_lock_settings_card.dart';
import 'max_calls_toggle.dart';
import 'settings_card.dart';

class PrivacySettingsSection extends StatelessWidget {
  const PrivacySettingsSection({super.key});

  @override
  Widget build(BuildContext context) => const Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AppLockSettingsCard(),
          CrashReportingToggle(),
          SizedBox(height: SettingsSurface.gap),
          ReadReceiptsToggle(),
          SizedBox(height: SettingsSurface.gap),
          AlwaysAnonymousToggle(),
          SizedBox(height: SettingsSurface.gap),
          MaxCallsToggle(),
        ],
      );
}
