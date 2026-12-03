import 'package:flutter/material.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;

/// A shareable link in full, selectable, with a copy button inside the
/// field. Invitations and the contact address show their links this way.
/// Without a [label] the field stands under its section's own heading.
class LinkField extends StatelessWidget {
  const LinkField({super.key, this.label, required this.uri, this.onCopy});

  final String? label;
  final String uri;
  final VoidCallback? onCopy;

  @override
  Widget build(BuildContext context) {
    final colors = MoshColors.of(context);
    final l = AppLocalizations.of(context)!;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (label case final label?) ...[
          Text(label,
              style: Theme.of(context)
                  .textTheme
                  .labelMedium
                  ?.copyWith(color: colors.onSurfaceVariant)),
          const SizedBox(height: 8),
        ],
        Container(
          padding: const EdgeInsetsDirectional.fromSTEB(14, 6, 6, 6),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(10),
            color: colors.surfaceContainerLowest,
            border: Border.all(color: colors.outlineVariant),
          ),
          child: Row(children: [
            Expanded(
              child: SelectableText(
                uri,
                style: Theme.of(context)
                    .textTheme
                    .bodySmall!
                    .copyWith(color: colors.onSurface),
              ),
            ),
            const SizedBox(width: 8),
            IconButton(
              onPressed: onCopy,
              tooltip: l.onboardCopyLink,
              icon: const Icon(MoshIcons.copy, size: 18),
            ),
          ]),
        ),
      ],
    );
  }
}
