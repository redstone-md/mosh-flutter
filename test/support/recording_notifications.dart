import 'dart:async';

import 'package:flutter_local_notifications/flutter_local_notifications.dart';

/// A recording fake of the notifications plugin: `show` records every call
/// (id, title, body) so a test can assert the toast gate fired + the body
/// text. `noSuchMethod` covers the rest so any unmocked call surfaces
/// loudly (the notifications-provider-test convention).
class RecordingNotifications implements FlutterLocalNotificationsPlugin {
  final List<
      ({
        int id,
        String? title,
        String? body,
        String? payload,
        NotificationDetails? details,
      })> shows = [];

  @override
  Future<bool?> initialize({
    required InitializationSettings settings,
    DidReceiveNotificationResponseCallback? onDidReceiveNotificationResponse,
    DidReceiveBackgroundNotificationResponseCallback?
        onDidReceiveBackgroundNotificationResponse,
  }) async =>
      true;

  @override
  Future<void> show({
    required int id,
    String? title,
    String? body,
    NotificationDetails? notificationDetails,
    String? payload,
  }) async {
    shows.add((
      id: id,
      title: title,
      body: body,
      payload: payload,
      details: notificationDetails,
    ));
  }

  /// The ids taken away again.
  final List<int> cancels = [];

  /// Holds every cancel until completed, while set.
  Completer<void>? cancelGate;

  @override
  Future<void> cancel({required int id, String? tag}) async {
    cancels.add(id);
    await cancelGate?.future;
  }

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnimplementedError(' ${invocation.memberName}');
}
