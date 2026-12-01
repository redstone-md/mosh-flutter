import 'package:flutter/foundation.dart' show TargetPlatform;

/// Whether a select offers its choices in a bottom sheet rather than a
/// popover: on a phone, or in a window narrower than 600 px.
bool selectOpensSheet(double width, TargetPlatform platform) =>
    width < 600 ||
    platform == TargetPlatform.android ||
    platform == TargetPlatform.iOS;

/// What a closed select's well says: the [chosen] option's label. With
/// nothing chosen it says what the select is for, unless its [label] is
/// already drawn above it ([showLabel]).
String selectWellText(
        {required String? chosen,
        required String label,
        required bool showLabel}) =>
    chosen ?? (showLabel ? '' : label);
