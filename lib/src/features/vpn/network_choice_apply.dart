import 'package:flutter/foundation.dart';

import 'package:mosh/src/platform/desktop_app_relauncher.dart';

/// How a saved network choice reaches the running Moss node on this host.
enum NetworkChoiceApply {
  /// Mosh starts a replacement process itself (Windows).
  relaunch,

  /// The person has to close Mosh and open it again.
  manualRestart,

  /// The node moves to the chosen network while it runs (iOS), where an app
  /// cannot relaunch itself and the network changes under it all day.
  live;

  static NetworkChoiceApply of(
    DesktopAppRelauncher relauncher, {
    TargetPlatform? platform,
  }) {
    if (relauncher.supported) return relaunch;
    return (platform ?? defaultTargetPlatform) == TargetPlatform.iOS
        ? live
        : manualRestart;
  }

  /// Whether Mosh may interrupt with the VPN question. Only where a yes takes
  /// effect on its own: asking and then requiring a manual restart would leave
  /// the answer silently unapplied.
  bool get prompts => this != manualRestart;

  bool get isLive => this == live;
}
