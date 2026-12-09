import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:mosh/src/routing/pane_stack.dart';
import 'package:mosh/src/app/mosh_theme.dart';
import 'package:mosh/src/routing/app_router.dart' show AppRoutes;
import 'package:mosh/src/routing/mosh_title_bar.dart';

import 'settings_content.dart';
import 'settings_nav.dart';
import 'settings_navigation.dart';

/// Sidebar plus useful content width. Narrow windows use list/detail navigation.
const double kSettingsTwoPaneMinWidth = 800;

class SettingsScreen extends ConsumerStatefulWidget {
  const SettingsScreen({super.key});

  @override
  ConsumerState<SettingsScreen> createState() => _SettingsScreenState();
}

class _SettingsScreenState extends ConsumerState<SettingsScreen> {
  bool _showSection = false;

  void _select(SettingsSection section) {
    ref.read(settingsSectionProvider.notifier).select(section);
    setState(() => _showSection = true);
  }

  void _exit() {
    _rememberDefault(
        MediaQuery.sizeOf(context).width >= kSettingsTwoPaneMinWidth);
    final router = GoRouter.maybeOf(context);
    if (router == null) return;
    if (router.canPop()) {
      router.pop();
    } else {
      router.go(AppRoutes.sessions);
    }
  }

  void _rememberDefault(bool wide, {bool defer = false}) {
    if (wide) {
      final notifier = ref.read(settingsSectionProvider.notifier);
      // Declarative navigation can remove this route during Navigator.build.
      if (defer) {
        scheduleMicrotask(notifier.rememberDefault);
      } else {
        notifier.rememberDefault();
      }
    }
  }

  void _back(bool wide) {
    if (!wide && _showSection) {
      setState(() => _showSection = false);
    } else {
      _exit();
    }
  }

  @override
  Widget build(BuildContext context) {
    final section = ref.watch(settingsSectionProvider) ?? SettingsSection.sound;
    return LayoutBuilder(builder: (context, constraints) {
      final wide = constraints.maxWidth >= kSettingsTwoPaneMinWidth;
      return PopScope<Object?>(
        canPop: wide || !_showSection,
        onPopInvokedWithResult: (didPop, _) {
          _rememberDefault(wide, defer: didPop);
          if (!didPop) _back(wide);
        },
        child: CallbackShortcuts(
          bindings: {
            const SingleActivator(LogicalKeyboardKey.escape): () => _back(wide),
          },
          child: Focus(
            autofocus: true,
            child: Scaffold(
              body: SafeArea(
                child: wide ? _wide(section) : _narrow(section),
              ),
            ),
          ),
        ),
      );
    });
  }

  Widget _wide(SettingsSection section) => Column(
        children: [
          if (MoshTitleBar.standsAlone(context)) const MoshTitleBar.brand(),
          Expanded(
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                SizedBox(
                  width: SettingsNav.sidebarWidth,
                  child: Material(
                    color: MoshColors.of(context).surfaceContainerLow,
                    child: SettingsNav(
                      sidebar: true,
                      selected: section,
                      onSelect: _select,
                      onExit: _exit,
                    ),
                  ),
                ),
                Expanded(
                  child: SettingsContent(
                      key: ValueKey(section), section: section, wide: true),
                ),
              ],
            ),
          ),
        ],
      );

  /// The open section is a page over the list, so it slides like one and
  /// the iOS edge swipe returns to the list.
  Widget _narrow(SettingsSection section) => PaneStack(
        base: SettingsNav(selected: section, onSelect: _select, onExit: _exit),
        top: _showSection
            ? SettingsContent(
                key: ValueKey(section),
                section: section,
                wide: false,
                onBack: () => _back(false))
            : null,
        onPop: () => setState(() => _showSection = false),
      );
}
