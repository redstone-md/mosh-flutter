import 'package:mosh/src/rust/plus/types.dart';

/// Whether [snapshot] holds native-verified, unexpired evidence for a Mosh+
/// badge at [nowMs]: this device's own membership when [own], else a badge
/// shared for [identity]. A membership the last native read called active
/// still lapses at its end.
bool plusBadgeVisible(
  PlusSnapshot? snapshot, {
  required bool own,
  String? identity,
  required int nowMs,
}) {
  if (snapshot == null) return false;
  if (own) {
    return snapshot.active &&
        snapshot.visible &&
        (snapshot.expiresAtMs?.toInt() ?? 0) > nowMs;
  }
  return snapshot.peerBadges.any((badge) =>
      badge.identity == identity && badge.expiresAtMs.toInt() > nowMs);
}
