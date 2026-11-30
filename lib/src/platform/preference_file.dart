import 'dart:io';

/// One UI preference kept in a file of its own in [directory], the app's
/// data directory, which is null before it is resolved.
/// A failed write keeps the old value, as the new one replaces it in a single
/// rename, and the writes of one file stay in the order they were asked for.
class PreferenceFile {
  PreferenceFile(this.directory, this.name);

  final Directory? directory;
  final String name;
  Future<void> _writes = Future.value();

  File? get _file =>
      directory == null ? null : File('${directory!.path}/$name');

  /// What the file holds; throws a [FileSystemException] when it cannot be
  /// read and returns null without a directory.
  String? read() => _file?.readAsStringSync();

  Future<void> write(String value) {
    final result = _writes.then((_) => _write(value));
    _writes = result.then((_) {}, onError: (Object _, StackTrace __) {});
    return result;
  }

  Future<void> _write(String value) async {
    final file = _file;
    if (file == null) {
      throw StateError('Application data directory is not initialized');
    }
    await directory!.create(recursive: true);
    final temporary = File('${file.path}.tmp');
    await temporary.writeAsString(value, flush: true);
    await temporary.rename(file.path);
  }
}
