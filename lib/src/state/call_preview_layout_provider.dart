import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/platform/app_data_dir.dart';
import 'package:mosh/src/platform/preference_file.dart';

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

/// Where your own camera stands in the open call and how large it is: its
/// longer side as a share of the shorter side of the room it has there, so
/// it keeps its size to the window as the window changes.
@immutable
class CallPreviewLayout {
  const CallPreviewLayout(
      {this.corner = CallPreviewCorner.bottomRight, this.size = 0.4});

  final CallPreviewCorner corner;
  final double size;

  CallPreviewLayout copyWith({CallPreviewCorner? corner, double? size}) =>
      CallPreviewLayout(corner: corner ?? this.corner, size: size ?? this.size);

  @override
  bool operator ==(Object other) =>
      other is CallPreviewLayout &&
      other.corner == corner &&
      other.size == size;

  @override
  int get hashCode => Object.hash(corner, size);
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

  CallPreviewLayout read() {
    try {
      final json = jsonDecode(_file.read() ?? '{}');
      if (json is! Map) return const CallPreviewLayout();
      final size = json['size'];
      return CallPreviewLayout(
        corner: CallPreviewCorner.values.asNameMap()[json['corner']] ??
            CallPreviewCorner.bottomRight,
        size: size is num && size.isFinite && size > 0
            ? size.toDouble()
            : const CallPreviewLayout().size,
      );
    } on FileSystemException {
      return const CallPreviewLayout();
    } on FormatException {
      return const CallPreviewLayout();
    }
  }

  Future<void> write(CallPreviewLayout layout) => _file
      .write(jsonEncode({'corner': layout.corner.name, 'size': layout.size}));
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
      debugPrint('Call preview layout not saved: $error');
    }
  }
}
