import 'dart:async';
import 'dart:ui' show Locale, PlatformDispatcher;

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/background/android_waiting_owner.dart';
import 'package:mosh/src/features/lock/android_app_access.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';
import 'package:mosh/src/state/locale_provider.dart';
import 'package:mosh/src/state/notifications_provider.dart'
    show
        flutterLocalNotificationsPluginProvider,
        moshNotificationDetails,
        notificationsReadyProvider;
import 'package:mosh/src/state/window_focus_provider.dart';

/// Raises one OS notification per incoming message request that arrives
/// while the window is unfocused. It says only "New message request": never
/// the sender's name or texts (ADR 0056). Requests already listed at the
/// first load are not news. On Android with background delivery attached,
/// the native publisher raises the same alert instead. Watch it once beside
/// the chat list.
final contactRequestAlertsProvider = Provider<void>((ref) {
  Set<String>? known;
  ref.listen(contactRequestsProvider, (_, next) {
    final requests = next.value;
    if (requests == null) return;
    final incoming = {
      for (final request in requests)
        if (request.incoming) request.requestId,
    };
    final fresh =
        known == null ? const <String>{} : incoming.difference(known!);
    known = incoming;
    if (fresh.isNotEmpty) unawaited(_alert(ref, fresh));
  }, fireImmediately: true);
});

/// Waits for notifications to start, so a request that came meanwhile is
/// shown once they can be.
Future<void> _alert(Ref ref, Set<String> requestIds) async {
  // Android's background publisher alerts requests itself (MOSH-168), as it
  // does messages; a resume behind the app lock would alert them twice.
  if (ref.read(androidWaitingOwnerProvider)?.attached == true ||
      !await ref.read(notificationsReadyProvider.future) ||
      !ref.mounted) {
    return;
  }
  final focused = await ref.read(windowFocusProvider)() &&
      ref.read(androidAppAccessProvider)?.chatsInteractive != false;
  if (focused || !ref.mounted) return;
  final body = _strings(ref.read(localeProvider)).contactRequestNotification;
  final plugin = ref.read(flutterLocalNotificationsPluginProvider);
  for (final requestId in requestIds) {
    try {
      await plugin.show(
        id: requestId.hashCode.abs(),
        title: 'Mosh',
        body: body,
        notificationDetails: moshNotificationDetails,
      );
    } catch (_) {
      // Notification host unavailable; the chat list still shows the request.
    }
  }
}

/// The app's strings for the chosen locale, or the system's, falling back
/// to the first supported language as MaterialApp does.
AppLocalizations _strings(Locale? chosen) {
  final locale = chosen ?? PlatformDispatcher.instance.locale;
  final supported = AppLocalizations.supportedLocales
      .any((candidate) => candidate.languageCode == locale.languageCode);
  return lookupAppLocalizations(
      supported ? locale : AppLocalizations.supportedLocales.first);
}
