import 'dart:convert' show LineSplitter, Utf8Decoder;
import 'dart:io' show Directory, File;
import 'dart:math' show Random;

import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/src/gateway/bridge_facade.dart';
import 'package:mosh/src/state/gateway_provider.dart';

import 'identifier_scrubber.dart';

/// The file the log is shared as; rewritten on every share.
const String fieldLogExportName = 'mosh-log.txt';

/// Call lines name the picked microphone and speaker, which can carry a
/// person's name ("Olga's AirPods").
final RegExp _device = RegExp(r'\b(input|output)=(?!default;)([^;]*);');

/// Joins the field log's files, oldest first, into one text file named
/// [name] in [directory], scrubbed line by line: addresses, onions, ids,
/// keys and device names become labels hashed with a salt drawn for this
/// export alone, so one id keeps one label within the file and none links
/// to another export. `null` while nothing has been logged.
Future<File?> exportFieldLog(
  BridgeFacade bridge,
  Directory directory, {
  String name = fieldLogExportName,
}) async {
  final files = await bridge.logFiles();
  if (files.isEmpty) return null;
  final scrubber = IdentifierScrubber(salt: _exportSalt());
  final export = File('${directory.path}/$name');
  final sink = export.openWrite();
  try {
    for (final path in files.reversed) {
      final lines = File(path)
          .openRead()
          .transform(const Utf8Decoder(allowMalformed: true))
          .transform(const LineSplitter());
      await for (final line in lines) {
        sink.writeln(_scrubLine(scrubber, line));
      }
    }
  } finally {
    await sink.close();
  }
  return export;
}

String _scrubLine(IdentifierScrubber scrubber, String line) =>
    scrubber.scrub(line).replaceAllMapped(
        _device, (m) => '${m[1]}=${scrubber.label('device', m[2]!)};');

String _exportSalt() {
  final random = Random.secure();
  return List.generate(
      16, (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0')).join();
}

/// Writes the scrubbed log for sharing and answers its path; `null` while
/// empty.
final fieldLogExportProvider = Provider<Future<String?> Function()>((ref) {
  final bridge = ref.watch(bridgeFacadeProvider);
  return () async => (await exportFieldLog(bridge, Directory.systemTemp))?.path;
});
