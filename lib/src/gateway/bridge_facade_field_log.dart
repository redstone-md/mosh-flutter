part of 'bridge_facade.dart';

/// The field log beyond its files (`logFiles`): the detailed diagnostics
/// switch, and Flutter's own lines.
mixin FieldLogBridge {
  /// A file read, so settings can show it before any runtime exists.
  Future<bool> detailedDiagnostics() => field_log_api.detailedDiagnostics();

  Future<void> setDetailedDiagnostics({required bool enabled}) =>
      field_log_api.setDetailedDiagnostics(enabled: enabled);

  /// A transition or failure on the Flutter side; repeats fold in the log.
  Future<void> writeAppLog(AppLogLevel level, String message) =>
      field_log_api.writeAppLog(level: level, message: message);
}
