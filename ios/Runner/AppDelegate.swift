import Flutter
import UIKit
import UserNotifications

@main
@objc class AppDelegate: FlutterAppDelegate {
  /// The process's one engine, running from launch. A call push starts the
  /// app with no scene and no window, and the call must ring, connect and
  /// play before one exists; the scene shows this engine when it connects.
  lazy var engine = FlutterEngine(name: "mosh")
  private var callVideo: CallVideo?
  private var callPermissions: FlutterMethodChannel?

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    ignoreBrokenPipes()
    CallMedia.register()
    SystemCalls.shared.start()
    engine.run()
    GeneratedPluginRegistrant.register(with: engine)
    if let registrar = engine.registrar(forPlugin: "MoshCallVideo") {
      callVideo = CallVideo(registrar: registrar)
      callPermissions = CallCamera.handlePermissions(registrar.messenger())
    }
    SystemCalls.shared.attach(engine.binaryMessenger)
    // iOS shows no banner for an app on screen unless the notification
    // centre's delegate asks for one. flutter_local_notifications answers
    // for its own notifications through this delegate (its README), so a
    // message for a chat other than the open one alerts while Mosh is open.
    UNUserNotificationCenter.current().delegate = self as? UNUserNotificationCenterDelegate
    // The token for "New message" alerts; showing them needs the
    // notification permission the app asks for on its own.
    application.registerForRemoteNotifications()
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  /// A write to a socket or pipe whose peer is gone raises SIGPIPE, which
  /// kills the app unless ignored; ignored, the write returns EPIPE. Moss's
  /// networking and the audio streams rely on that, as on macOS. Builds that
  /// ignored it at launch still died of SIGPIPE in the background (Sentry
  /// FLUTTER-9), so something linked in sets it back: it is ignored again
  /// at every move between foreground and background.
  private func ignoreBrokenPipes() {
    signal(SIGPIPE, SIG_IGN)
    for name in [
      UIApplication.didEnterBackgroundNotification,
      UIApplication.willEnterForegroundNotification,
    ] {
      NotificationCenter.default.addObserver(forName: name, object: nil, queue: nil) { _ in
        signal(SIGPIPE, SIG_IGN)
      }
    }
  }

  override func application(
    _ application: UIApplication,
    didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data
  ) {
    SystemCalls.shared.alertToken = deviceToken
    super.application(application, didRegisterForRemoteNotificationsWithDeviceToken: deviceToken)
  }
}
