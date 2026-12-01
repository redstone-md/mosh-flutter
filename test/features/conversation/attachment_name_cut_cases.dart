// How a file's name is cut to fit one line of its card. Width is counted
// in characters here, so the examples read without a text painter.
import 'package:flutter/widgets.dart' show StringCharacters;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/file_card_name.dart';

/// A line that holds [width] characters.
bool Function(String) _line(int width) =>
    (candidate) => candidate.characters.length <= width;

void main() {
  group('middleCut', () {
    test('a name that fits', () {
      expect(middleCut('report.pdf', fits: _line(10)), 'report.pdf');
    });

    test('a name one character too long', () {
      expect(middleCut('reports-2026.pdf', fits: _line(15)), 'repor…-2026.pdf');
    });

    test('a long name keeps its start and its last nine characters', () {
      expect(
          middleCut('trail-map-with-every-waypoint-final-v3.zip',
              fits: _line(20)),
          'trail-map-…al-v3.zip');
    });

    test('a name of nine characters is never cut', () {
      expect(middleCut('notes.txt', fits: _line(3)), 'notes.txt');
    });

    test('a line too narrow for any cut keeps one character', () {
      expect(middleCut('quarterly-report.pdf', fits: _line(3)), 'q…eport.pdf');
    });

    test('an emoji name is cut between whole emoji', () {
      expect(middleCut('${'🏕️' * 20}.zip', fits: _line(12)),
          '${'🏕️' * 2}…${'🏕️' * 5}.zip');
    });
  });
}
