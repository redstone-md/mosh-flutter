/// Below this width at normal text scale, Peer status shows only its icon.
const double _kCompactWidth = 640;

/// The same while a minimized call's plate stands beside it.
const double _kCompactWidthWithCall = 960;

/// Below this width at normal text scale, the bar shows the mark alone.
const double _kNameWidth = 480;

/// Whether a title bar [width] wide, with text at [textScale], has room for
/// the product name beside the mark.
bool titleBarShowsName(double width, double textScale) =>
    width >= _kNameWidth * textScale;

/// Whether a title bar [width] wide, with text at [textScale], shrinks the
/// state pill to its dot; a minimized [call] beside it needs more room.
bool titleBarPillCompact(double width, double textScale,
        {required bool call}) =>
    width < (call ? _kCompactWidthWithCall : _kCompactWidth) * textScale;
