import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/platform/preference_file.dart';

/// A preference file in a fresh directory of its own.
Future<(PreferenceFile, Directory)> _open() async {
  final dir = await Directory.systemTemp.createTemp('mosh-preference-');
  addTearDown(() => dir.delete(recursive: true));
  return (PreferenceFile(dir, 'choice'), dir);
}

void main() {
  group('PreferenceFile', () {
    group('text round trip', () {
      test('a written value', () async {
        final (file, _) = await _open();
        await file.write('ru');
        expect(file.read(), 'ru');
      });

      test('nothing written', () async {
        final (file, _) = await _open();
        expect(file.read(), isNull);
      });

      test('no data directory yet', () {
        expect(PreferenceFile(null, 'choice').read(), isNull);
      });

      test('bytes that are not UTF-8', () async {
        final (file, dir) = await _open();
        await File('${dir.path}/choice').writeAsBytes([0xff]);
        expect(file.read(), isNull);
      });

      test('a data directory not created yet', () async {
        final (_, dir) = await _open();
        final file = PreferenceFile(Directory('${dir.path}/later'), 'choice');
        await file.write('ru');
        expect(file.read(), 'ru');
      });
    });

    group('JSON round trip', () {
      test('a written object', () async {
        final (file, _) = await _open();
        await file.writeJson({'width': 300, 'collapsed': true});
        expect(file.readJson(), {'width': 300, 'collapsed': true});
      });

      test('nothing written', () async {
        final (file, _) = await _open();
        expect(file.readJson(), <String, Object?>{});
      });

      test('JSON that is not an object', () async {
        final (file, _) = await _open();
        await file.write('[1]');
        expect(file.readJson(), <String, Object?>{});
      });

      test('text that is not JSON', () async {
        final (file, _) = await _open();
        await file.write('nope');
        expect(file.readJson(), <String, Object?>{});
      });
    });

    group('write', () {
      test('no data directory yet', () async {
        await expectLater(
            PreferenceFile(null, 'choice').write('ru'), throwsStateError);
      });

      test('writes asked for at once land in the order asked', () async {
        final (file, _) = await _open();
        await Future.wait([file.write('en'), file.write('ru')]);
        expect(file.read(), 'ru');
      });

      test('a refused write keeps the old value', () async {
        final (file, dir) = await _open();
        await file.write('en');
        await Directory('${dir.path}/choice.tmp').create();
        await expectLater(
            file.write('ru'), throwsA(isA<FileSystemException>()));
        expect(file.read(), 'en');
      });

      test('a write after a refused one lands', () async {
        final (file, dir) = await _open();
        final obstacle = await Directory('${dir.path}/choice.tmp').create();
        final refused = file.write('en');
        await expectLater(refused, throwsA(isA<FileSystemException>()));
        await obstacle.delete();
        await file.write('ru');
        expect(file.read(), 'ru');
      });
    });
  });
}
