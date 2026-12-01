import 'package:flutter/widgets.dart' show StringCharacters;

/// Characters kept at the end of a name that is cut.
const int _kept = 9;

/// [name] as it shows on one line: whole when it [fits], or its longest
/// start that fits beside an ellipsis and its last characters, so the
/// extension shows. Counted in characters, so an emoji in a name is never
/// cut in half; at least one character of the start stays.
String middleCut(String name, {required bool Function(String) fits}) {
  final chars = name.characters;
  if (chars.length <= _kept || fits(name)) return name;
  final end = chars.takeLast(_kept);
  var kept = 1, tooLong = chars.length - _kept;
  while (tooLong - kept > 1) {
    final mid = (kept + tooLong) ~/ 2;
    if (fits('${chars.take(mid)}…$end')) {
      kept = mid;
    } else {
      tooLong = mid;
    }
  }
  return '${chars.take(kept)}…$end';
}
