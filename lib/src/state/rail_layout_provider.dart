import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/platform/app_data_dir.dart';
import 'package:mosh/src/platform/preference_file.dart';
import 'package:mosh/src/features/diagnostics/app_log.dart';

/// The desktop chat list's chosen width and whether it is collapsed to its
/// avatar strip. A null [width] means the window-relative default.
@immutable
class RailLayout {
  const RailLayout({this.width, this.collapsed = false});

  /// The layout stored as [json]; a missing or invalid field takes its
  /// default.
  factory RailLayout.fromJson(Map<String, Object?> json) {
    final width = json['width'];
    return RailLayout(
      width: width is num && width.isFinite ? width.toDouble() : null,
      collapsed: json['collapsed'] == true,
    );
  }

  final double? width;
  final bool collapsed;

  Map<String, Object?> toJson() => {'width': width, 'collapsed': collapsed};

  RailLayout copyWith({double? width, bool? collapsed}) => RailLayout(
      width: width ?? this.width, collapsed: collapsed ?? this.collapsed);

  @override
  bool operator ==(Object other) =>
      other is RailLayout &&
      other.width == width &&
      other.collapsed == collapsed;

  @override
  int get hashCode => Object.hash(width, collapsed);
}

final railLayoutStoreProvider = Provider<RailLayoutStore>((ref) {
  final path = appDataDir();
  return RailLayoutStore(path == null ? null : Directory(path));
});

/// UI preference only. Missing or invalid data means the default layout.
class RailLayoutStore {
  RailLayoutStore(Directory? directory)
      : _file = PreferenceFile(directory, 'chat-list-layout');
  final PreferenceFile _file;

  RailLayout read() => RailLayout.fromJson(_file.readJson());

  Future<void> write(RailLayout layout) => _file.writeJson(layout.toJson());
}

final railLayoutProvider =
    NotifierProvider<RailLayoutNotifier, RailLayout>(RailLayoutNotifier.new);

/// The chat list layout. A drag updates it live and saves once it ends;
/// a lost save only costs the choice on the next launch.
class RailLayoutNotifier extends Notifier<RailLayout> {
  @override
  RailLayout build() => ref.watch(railLayoutStoreProvider).read();

  /// Shows [layout] without saving it, for every step of a drag.
  void preview(RailLayout layout) => state = layout;

  /// Shows and saves [layout].
  Future<void> set(RailLayout layout) {
    state = layout;
    return save();
  }

  Future<void> toggle() => set(state.copyWith(collapsed: !state.collapsed));

  Future<void> save() async {
    try {
      await ref.read(railLayoutStoreProvider).write(state);
    } on Object catch (error) {
      appLog(AppLogLevel.warn, 'chat list layout not saved: $error');
    }
  }
}
