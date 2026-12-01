import 'package:flutter/material.dart';

/// [theme] under the platform's reduce-motion setting. Ink ripples are
/// motion, so with [reduceMotion] on every InkWell below drops its splash.
ThemeData moshMotionTheme(ThemeData theme, {required bool reduceMotion}) =>
    reduceMotion
        ? theme.copyWith(splashFactory: NoSplash.splashFactory)
        : theme;
