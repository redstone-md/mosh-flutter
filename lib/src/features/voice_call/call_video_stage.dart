import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_theme.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/shared/avatar.dart';

import 'call_video_textures.dart';
import 'call_video_surfaces.dart';

/// The Call video stage card: a stage on the lowest tone, as large as what
/// holds it lets it be. It has the shape of the picture that fills it, so a
/// frame from a phone held upright is not shrunk into a wide stage, and is
/// 16:9 until a picture arrives. It shows the other side's video with your own
/// camera in its corner, your camera alone, or who the video is awaited from.
/// Presentation only. Pixel changes never animate; stage presence may fade.
class CallVideoStage extends StatelessWidget {
  const CallVideoStage(
      {super.key,
      required this.video,
      required this.peer,
      this.alwaysVisible = false,
      this.remoteCamera = false,
      this.previewElsewhere = false});
  final ValueListenable<CallVideoPictures> video;
  final String peer;
  final bool remoteCamera;
  final bool alwaysVisible;

  /// Whether what holds the stage shows your own camera over the other
  /// side's video itself, as the open call does; the stage then leaves it
  /// out and reports no surface for it.
  final bool previewElsewhere;

  /// Whether a stage over [pictures] has anything to show.
  static bool shows(CallVideoPictures pictures, {required bool remoteCamera}) =>
      remoteCamera || pictures.remote != null || pictures.local != null;

  /// Whether a stage over [pictures] is the other side's, with your own
  /// camera, if any, over it rather than alone on the stage.
  static bool showsRemote(CallVideoPictures pictures,
          {required bool remoteCamera}) =>
      remoteCamera || pictures.remote != null;

  @override
  Widget build(BuildContext context) =>
      ValueListenableBuilder<CallVideoPictures>(
        valueListenable: video,
        builder: (context, pictures, _) => AnimatedSwitcher(
          duration: MediaQuery.disableAnimationsOf(context)
              ? Duration.zero
              : const Duration(milliseconds: 150),
          switchInCurve: Curves.easeInOut,
          switchOutCurve: Curves.easeInOut,
          child: !alwaysVisible && !shows(pictures, remoteCamera: remoteCamera)
              ? const SizedBox.shrink(key: ValueKey(false))
              : _stage(context, pictures),
        ),
      );

  Widget _stage(BuildContext context, CallVideoPictures pictures) {
    final remoteStage = showsRemote(pictures, remoteCamera: remoteCamera);
    final filling = pictures.remote ?? (remoteStage ? null : pictures.local);
    return AspectRatio(
      key: const ValueKey(true),
      aspectRatio: filling?.aspectRatio ?? 16 / 9,
      child: LayoutBuilder(
          builder: (context, box) => CallVideoSurfaceReport(
              _surfaces(context, box.biggest, remoteStage),
              child: RepaintBoundary(
                  child: ColoredBox(
                      color: MoshColors.of(context).surfaceContainerLowest,
                      child: Stack(
                          fit: StackFit.expand,
                          children: _layers(context, pictures, box.biggest,
                              remoteStage: remoteStage)))))),
    );
  }

  List<Widget> _layers(
      BuildContext context, CallVideoPictures pictures, Size stage,
      {required bool remoteStage}) {
    final remote = pictures.remote;
    final preview = pictures.local;
    final l = AppLocalizations.of(context)!;
    return [
      if (remote != null)
        _picture(remote, l.callRemoteVideo(peer))
      else if (remoteStage)
        _waiting(context, l.callWaitingForVideo)
      else if (preview != null)
        _picture(preview, l.callLocalPreview)
      else
        Center(
            child: Semantics(
                label: peer, child: const Icon(MoshIcons.person, size: 32))),
      if (remoteStage && preview != null && !previewElsewhere)
        _preview(preview, l.callLocalPreview, stage),
    ];
  }

  /// Who the video is awaited from; a stage too small for it scales it down.
  Widget _waiting(BuildContext context, String status) => Center(
      child: FittedBox(
          fit: BoxFit.scaleDown,
          child: Padding(
              padding: const EdgeInsets.all(MoshSpace.s2),
              child: Column(
                  mainAxisSize: MainAxisSize.min,
                  spacing: MoshSpace.s3,
                  children: [
                    ExcludeSemantics(child: Avatar(name: peer, radius: 32)),
                    Text(status,
                        style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                            color: MoshColors.of(context).onSurfaceVariant)),
                  ]))));

  /// The preview is the inset over remote video, else the whole stage.
  CallVideoSurfaces _surfaces(
      BuildContext context, Size stage, bool remoteStage) {
    final local = !remoteStage
        ? CallVideoSurfaces.of(context, stage)
        : previewElsewhere
            ? CallVideoSurfaces.unshown
            : CallVideoSurfaces.of(context, _previewPlace(stage).room);
    return CallVideoSurfaces(
        local: local, remote: CallVideoSurfaces.of(context, stage));
  }

  /// Where your own camera stands over the other side's video: how far from
  /// the edges of the [stage], and the room it has there, a share of the
  /// stage's width and the height its inset leaves. Both grow with the
  /// stage. A stage too flat for the inset leaves no height, never less.
  static ({double inset, Size room}) _previewPlace(Size stage) {
    final inset = stage.width * _previewInsetShare;
    return (
      inset: inset,
      room: Size(
          stage.width * _previewShare, math.max(0, stage.height - inset * 2)),
    );
  }

  /// Your own camera in the lower right corner of the [stage].
  Widget _preview(CallVideoPicture picture, String label, Size stage) {
    final place = _previewPlace(stage);
    return Align(
      alignment: Alignment.bottomRight,
      child: Padding(
          padding: EdgeInsets.all(place.inset),
          child: SizedBox(
              width: place.room.width,
              child: AspectRatio(
                  aspectRatio: picture.aspectRatio,
                  child: CallPreviewFrame(picture: picture, label: label)))),
    );
  }
}

/// Your own camera framed over the other side's video, filling its box;
/// a [focused] one shows the focus ring for its edge.
class CallPreviewFrame extends StatelessWidget {
  const CallPreviewFrame(
      {super.key,
      required this.picture,
      required this.label,
      this.focused = false});
  final CallVideoPicture picture;
  final String label;
  final bool focused;

  @override
  Widget build(BuildContext context) {
    final colors = MoshColors.of(context);
    return DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
            borderRadius: _previewCorners,
            border: focused
                ? Border.all(color: colors.focusRing, width: MoshBorder.thick)
                : Border.all(color: colors.outlineVariant)),
        child: ClipRRect(
            borderRadius: _previewCorners, child: _picture(picture, label)));
  }
}

/// A lane's frames as the core sends them; your own camera comes mirrored
/// already when the setting asks, just as the peer gets it.
Widget _picture(CallVideoPicture picture, String label) => Semantics(
    // A node of its own: alone on the stage it would merge into the
    // window's.
    container: true,
    label: label,
    image: true,
    // A texture fills its box, so the frame's shape is kept here.
    child: Center(
        child: AspectRatio(
            aspectRatio: picture.aspectRatio,
            child: Texture(textureId: picture.id))));

/// Your own camera's share of the stage's width.
const _previewShare = 1 / 4;

/// Its distance from the stage's edges, as a share of that width: 8 px on
/// the Call video stage card's 480 px.
const _previewInsetShare = 1 / 60;
const _previewCorners = BorderRadius.all(Radius.circular(MoshRadius.small));
