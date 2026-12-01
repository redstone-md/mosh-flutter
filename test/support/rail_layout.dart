import 'package:mosh/src/state/rail_layout_provider.dart';

/// The chat list layout kept in memory instead of the app data directory.
/// A set [writeError] refuses the writes that follow it.
class MemoryRailLayoutStore extends RailLayoutStore {
  MemoryRailLayoutStore([this.saved]) : super(null);

  RailLayout? saved;
  int writes = 0;
  Object? writeError;

  @override
  RailLayout read() => saved ?? const RailLayout();

  @override
  Future<void> write(RailLayout layout) async {
    if (writeError case final error?) throw error;
    writes++;
    saved = layout;
  }
}
