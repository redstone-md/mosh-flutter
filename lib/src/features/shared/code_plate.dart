import 'package:flutter/material.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_theme.dart';

final _group = RegExp(r'.{4}(?=.)');

/// [code] in groups of four characters, which are easier to read across to
/// another device. A field that takes such a code drops the spaces.
String groupCode(String code) =>
    code.replaceAllMapped(_group, (match) => '${match[0]} ');

/// The Code plate card: a plate set into a card to hold a code apart, named
/// by [label] over it. [code] is shown as given; group it with [groupCode].
class CodePlate extends StatelessWidget {
  const CodePlate({super.key, required this.label, required this.code});

  final String label;
  final String code;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Container(
      padding: const EdgeInsets.all(MoshSpace.s4),
      decoration: BoxDecoration(
        color: MoshColors.of(context).surfaceContainer,
        borderRadius: const BorderRadius.all(Radius.circular(MoshRadius.small)),
      ),
      child: Column(children: [
        Text(label, style: text.labelMedium),
        const SizedBox(height: MoshSpace.s1),
        SelectableText(code,
            textAlign: TextAlign.center,
            style: text.headlineMedium!
                .copyWith(fontFeatures: kLiveNumberFontFeatures)),
      ]),
    );
  }
}
