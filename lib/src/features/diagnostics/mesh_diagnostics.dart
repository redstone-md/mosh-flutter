import 'package:flutter/material.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/features/diagnostics/diagnostics_helpers.dart';
import 'package:mosh/src/features/diagnostics/diagnostics_rows.dart';
import 'package:mosh/src/features/diagnostics/diagnostics_sections.dart';
import 'package:mosh/src/rust/api/diagnostics.dart' show MossLibraryInfo;
import 'package:mosh/src/rust/conversation/mesh.dart';

/// Runtime mesh metrics, details and optional library diagnostics.
class MeshDiagnostics extends StatelessWidget {
  const MeshDiagnostics({
    super.key,
    required this.mesh,
    this.libraryInfo,
    this.peerAccountId,
  });

  /// The session's mesh info, or `null` while the mesh is still booting.
  final MeshInfo? mesh;

  /// What the loaded moss library reports about itself (spec #5), or `null`
  /// when the caller has no library read (legacy callers, tests that only
  /// exercise the mesh rows): the library rows stay off the panel then.
  final MossLibraryInfo? libraryInfo;

  /// The active DM counterpart's moss peer id. Non-null (DM panels only) is
  /// what turns the Peer RTT row on: a channel and a group have no single
  /// counterpart, so asking about one would be a lie.
  final String? peerAccountId;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    if (mesh == null) {
      return DiagnosticsGroup(
        label: l.diagGroupMossNetwork,
        children: [
          DiagnosticsEmptyState(
            title: l.diagMeshBootingTitle,
            description: l.diagMeshBootingBody,
          ),
        ],
      );
    }
    final m = mesh!;
    return DiagnosticsGroup(
      label: l.diagGroupMossNetwork,
      rows: meshRows(l, m,
          libraryInfo: libraryInfo, peerAccountId: peerAccountId),
      children: [_MetricGrid(mesh: m)],
    );
  }
}

/// The 2x2 `Metric` grid (Peers / NAT / Relay / Supernode) inside
/// `MeshDiagnostics`. Extracted so `MeshDiagnostics.build` stays
/// readable; private to this file.
class _MetricGrid extends StatelessWidget {
  const _MetricGrid({required this.mesh});

  final MeshInfo mesh;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    final supernode = supernodeStatus(mesh);
    final rows = [
      [
        Metric(
            label: l.summaryFactPeers,
            value: peerCount(mesh),
            detail: peerBreakdown(mesh)),
        Metric(
            label: l.summaryFactNat,
            value: natType(mesh),
            detail: 'reported type'),
      ],
      [
        Metric(
            label: l.summaryFactRelay,
            value: relayStatus(mesh),
            detail: relayBreakdown(mesh)),
        Metric(
            label: l.diagMetricSupernode,
            value: supernode.value,
            detail: supernode.detail),
      ],
    ];
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: MoshSpace.s2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          for (final (i, row) in rows.indexed) ...[
            if (i > 0) const SizedBox(height: MoshSpace.s3),
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                for (final (j, metric) in row.indexed) ...[
                  if (j > 0) const SizedBox(width: MoshSpace.s4),
                  Expanded(child: metric),
                ],
              ],
            ),
          ],
        ],
      ),
    );
  }
}

/// A reading with a note: a small label over its value, and under it what
/// the value is made of.
class Metric extends StatelessWidget {
  const Metric({
    super.key,
    required this.label,
    required this.value,
    required this.detail,
  });

  /// The metric label, already localized by the caller.
  final String label;

  /// The metric value, a data status token -- literal.
  final String value;

  /// The metric detail, a status token -- literal.
  final String detail;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(label, style: text.labelSmall),
        Text(value, style: text.titleSmall),
        Text(detail, style: text.bodySmall),
      ],
    );
  }
}
