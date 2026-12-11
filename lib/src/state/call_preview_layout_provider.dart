import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/platform/app_data_dir.dart';
import 'package:mosh/src/platform/preference_file.dart';
import 'package:mosh/src/features/diagnostics/app_log.dart';

/// A corner of the open call your own camera stands in.
enum CallPreviewCorner {
  topLeft(left: true, top: true),
  topRight(left: false, top: true),
  bottomLeft(left: true, top: false),
  bottomRight(left: false, top: false);

  const CallPreviewCorner({required this.left, required this.top});
  final bool left, top;

  static CallPreviewCorner of({required bool left, required bool top}) =>
      values.firstWhere((corner) => corner.left == left && corner.top == top);
}

/// Where your own camera stands in the open call and how large it is: the
/// [share] its longer side is of the shorter side of the room it has there, so
/// it keeps its size to the window as the window changes.
@immutable
class CallPreviewLayout {
  const CallPreviewLayout(
      {this.corner = CallPreviewCorner.bottomRight, this.share = 0.4});

  /// The layout stored as [json]; a missing or invalid field takes its
  /// default.
  factory CallPreviewLayout.fromJson(Map<String, Object?> json) {
    final share = json['share'];
    return CallPreviewLayout(
      corner: CallPreviewCorner.values.asNameMap()[json['corner']] ??
          CallPreviewCorner.bottomRight,
      share: share is num && share.isFinite && share > 0
          ? share.toDouble()
          : const CallPreviewLayout().share,
    );
  }

  final CallPreviewCorner corner;
  final double share;

  Map<String, Object?> toJson() => {'corner': corner.name, 'share': share};

  CallPreviewLayout copyWith({CallPreviewCorner? corner, double? share}) =>
      CallPreviewLayout(
          corner: corner ?? this.corner, share: share ?? this.share);

  @override
  bool operator ==(Object other) =>
      other is CallPreviewLayout &&
      other.corner == corner &&
      other.share == share;

  @override
  int get hashCode => Object.hash(corner, share);
}

final callPreviewLayoutStoreProvider = Provider<CallPreviewLayoutStore>((ref) {
  final path = appDataDir();
  return CallPreviewLayoutStore(path == null ? null : Directory(path));
});

/// UI preference only. Missing or invalid data means the default layout.
class CallPreviewLayoutStore {
  CallPreviewLayoutStore(Directory? directory)
      : _file = PreferenceFile(directory, 'call-preview-layout');
  final PreferenceFile _file;

  CallPreviewLayout read() => CallPreviewLayout.fromJson(_file.readJson());

  Future<void> write(CallPreviewLayout layout) =>
      _file.writeJson(layout.toJson());
}

final callPreviewLayoutProvider =
    NotifierProvider<CallPreviewLayoutNotifier, CallPreviewLayout>(
        CallPreviewLayoutNotifier.new);

/// Your own camera's place in the open call. A pinch or a drag of its edge
/// updates it live and saves once it ends; a lost save only costs the
/// choice on the next call.
class CallPreviewLayoutNotifier extends Notifier<CallPreviewLayout> {
  @override
  CallPreviewLayout build() => ref.watch(callPreviewLayoutStoreProvider).read();

  /// Shows [layout] without saving it, for every step of a gesture.
  void preview(CallPreviewLayout layout) => state = layout;

  /// Shows and saves [layout].
  Future<void> set(CallPreviewLayout layout) {
    state = layout;
    return save();
  }

  Future<void> save() async {
    try {
      await ref.read(callPreviewLayoutStoreProvider).write(state);
    } on Object catch (error) {
      appLog(AppLogLevel.warn, 'call preview layout not saved: $error');
    }
  }
}
