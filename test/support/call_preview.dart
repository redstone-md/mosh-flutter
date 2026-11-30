import 'package:mosh/src/state/call_preview_layout_provider.dart';

/// Your own camera's layout kept in memory instead of the app data
/// directory. A set [writeError] refuses the writes that follow it.
class MemoryCallPreviewLayoutStore extends CallPreviewLayoutStore {
  MemoryCallPreviewLayoutStore([this.saved]) : super(null);

  CallPreviewLayout? saved;
  Object? writeError;

  @override
  CallPreviewLayout read() => saved ?? const CallPreviewLayout();

  @override
  Future<void> write(CallPreviewLayout layout) async {
    if (writeError case final error?) throw error;
    saved = layout;
  }
}
