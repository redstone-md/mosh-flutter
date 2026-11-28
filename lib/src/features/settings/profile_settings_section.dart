import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/onboarding/display_name_form.dart';
import 'package:mosh/src/features/onboarding/first_run_provider.dart';

import 'settings_card.dart';
import 'language_settings_card.dart';
import 'package:mosh/src/features/plus/plus_provider.dart';
import 'package:mosh/src/features/plus/plus_settings_card.dart';

class ProfileSettingsSection extends ConsumerWidget {
  const ProfileSettingsSection({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context)!;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      const LanguageSettingsCard(),
      const SizedBox(height: SettingsSurface.gap),
      ref.watch(firstRunProfileProvider).when(
            loading: () => const Center(child: CircularProgressIndicator()),
            error: (_, __) => Column(children: [
              Text(l.firstRunLoadError),
              TextButton(
                  onPressed: () => ref.invalidate(firstRunProfileProvider),
                  child: Text(l.deviceLinkRetry)),
            ]),
            data: (profile) => SettingsCard(
                icon: MoshIcons.person,
                title: l.firstRunNameTitle,
                hint: l.firstRunNameScope,
                child: DisplayNameForm(
                    showPlus: true,
                    initialName: profile.displayName,
                    actionLabel: l.firstRunSaveName,
                    onSave:
                        ref.read(firstRunProfileProvider.notifier).saveName)),
          ),
      // The card draws nothing where Mosh+ is off, and then takes no gap.
      if (ref.watch(plusConfigProvider).enabled) ...const [
        SizedBox(height: SettingsSurface.gap),
        PlusSettingsCard(),
      ],
    ]);
  }
}
