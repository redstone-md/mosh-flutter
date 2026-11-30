import 'dart:convert' show base64Encode;
import 'dart:typed_data' show BytesBuilder, Uint8List;

import 'package:file_picker/file_picker.dart';
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:image_picker/image_picker.dart';
import 'package:image_picker_android/image_picker_android.dart';
import 'package:image_picker_platform_interface/image_picker_platform_interface.dart'
    show ImagePickerPlatform;
import 'package:mime/mime.dart' show lookupMimeType;

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart' show MoshControl;
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/app/mosh_menu_item.dart';
import 'package:mosh/src/app/mosh_sheet.dart';
import 'package:mosh/src/features/shared/thumbnail.dart'
    show createAttachmentPreviews;

/// Why the picker rejected the picked file. Maps to the localized message the
/// screen shows. [notAFile] and [unreadable] come from a pasted file path: a
/// directory, or a file that is gone or cannot be read.
enum AttachmentPickError { tooLarge, previewUnavailable, notAFile, unreadable }

class AttachmentPreviewException implements Exception {
  const AttachmentPreviewException();
}

/// Original file bytes plus a bounded inline miniature and a separate JPEG.
/// Non-media files carry neither preview; unreadable images are refused.
class PickedAttachment {
  const PickedAttachment({
    required this.fileName,
    required this.mime,
    required this.dataBase64,
    this.thumbnailBase64,
    this.previewBase64,
  });

  final String fileName;
  final String mime;
  final String dataBase64;
  final String? thumbnailBase64;
  final String? previewBase64;
}

typedef AttachmentPickedCallback = void Function(PickedAttachment attachment);
typedef AttachmentPickErrorCallback = void Function(AttachmentPickError error);

/// The ceiling on one attachment, however it arrives.
const int kAttachmentMaxBytes = 50 * 1024 * 1024;

/// Shared ingest for the paperclip, drop zone and clipboard.
/// Returns null over [maxBytes], or throws [AttachmentPreviewException] when
/// an image cannot produce both previews. The original bytes are unchanged.
Future<PickedAttachment?> ingestAttachment({
  required Uint8List bytes,
  required String fileName,
  required int maxBytes,
}) async {
  if (bytes.length > maxBytes) return null;
  final mime = lookupMimeType(fileName) ?? '';
  final previews = await createAttachmentPreviews(bytes, fileName);
  if (mime.startsWith('image/') && previews == null) {
    throw const AttachmentPreviewException();
  }
  return PickedAttachment(
    fileName: fileName,
    mime: mime,
    dataBase64: base64Encode(bytes),
    thumbnailBase64: previews?.miniatureBase64,
    previewBase64: previews?.previewBase64,
  );
}

/// Attaches [bytes] through [ingestAttachment], or reports why it cannot.
Future<void> attachBytes(
  Uint8List bytes,
  String fileName, {
  required int maxBytes,
  required AttachmentPickedCallback onAttach,
  required AttachmentPickErrorCallback onError,
}) async {
  final PickedAttachment? picked;
  try {
    picked = await ingestAttachment(
        bytes: bytes, fileName: fileName, maxBytes: maxBytes);
  } on AttachmentPreviewException {
    return onError(AttachmentPickError.previewUnavailable);
  }
  // Null only when the file outgrew the size reported before the read.
  if (picked == null) return onError(AttachmentPickError.tooLarge);
  onAttach(picked);
}

/// Attaches a picked, dropped or copied [file]. One over [maxBytes] is refused
/// before its bytes are read, so a 500 MB video never lands in RAM; one that
/// grows past it while being read is refused after at most one more chunk.
Future<void> attachFile(
  XFile file, {
  required int maxBytes,
  required AttachmentPickedCallback onAttach,
  required AttachmentPickErrorCallback onError,
}) async {
  if (await file.length() > maxBytes) {
    return onError(AttachmentPickError.tooLarge);
  }
  final read = BytesBuilder(copy: false);
  await for (final chunk in file.openRead()) {
    read.add(chunk);
    if (read.length > maxBytes) return onError(AttachmentPickError.tooLarge);
  }
  await attachBytes(read.takeBytes(), file.name,
      maxBytes: maxBytes, onAttach: onAttach, onError: onError);
}

/// Opens one native picker; null when it is closed without a choice.
typedef _Picker = Future<XFile?> Function();

/// Paperclip button that opens a native picker and produces a
/// [PickedAttachment] (or rejects with [AttachmentPickError]). On a phone it
/// first asks for a photo or video from the gallery or a file; on a desktop it
/// opens the file dialog at once.
///
/// Stateless because the picker state is transient (open -> read -> hand off);
/// the screen owns the `sending` flag + the post-send invalidate. The
/// `disabled` prop gates the button while a send is in flight.
class AttachmentPicker extends StatelessWidget {
  const AttachmentPicker({
    super.key,
    required this.disabled,
    required this.ariaLabel,
    required this.onPick,
    required this.onError,
    this.maxBytes = kAttachmentMaxBytes,
  });

  final bool disabled;
  final String ariaLabel;
  final AttachmentPickedCallback onPick;
  final AttachmentPickErrorCallback onError;
  final int maxBytes;

  Future<void> _attach(BuildContext context) async {
    final picker = MoshControl.touch(defaultTargetPlatform)
        ? await _askPicker(context)
        : _pickFile;
    final file = await picker?.call();
    if (file == null) return; // the sheet or the picker was closed
    await attachFile(file,
        maxBytes: maxBytes, onAttach: onPick, onError: onError);
  }

  Future<_Picker?> _askPicker(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    return showMoshSheet<_Picker>(context,
        title: l.attachmentSourceTitle,
        items: (choose) => [
              MoshMenuItem(
                  label: l.attachmentSourceMedia,
                  icon: MoshIcons.image,
                  onPressed: () => choose(_pickMedia)),
              MoshMenuItem(
                  label: l.attachmentSourceFile,
                  icon: MoshIcons.file,
                  onPressed: () => choose(_pickFile)),
            ]);
  }

  /// The system gallery: PHPicker on iOS, which asks for no library access
  /// without full metadata and hands HEIC over as JPEG, and the Android Photo
  /// Picker, which the plugin uses below API 36 only when told to.
  static Future<XFile?> _pickMedia() {
    final platform = ImagePickerPlatform.instance;
    if (platform is ImagePickerAndroid) platform.useAndroidPhotoPicker = true;
    return ImagePicker().pickMedia(requestFullMetadata: false);
  }

  Future<XFile?> _pickFile() async =>
      (await FilePicker.pickFile(type: FileType.any, dialogTitle: ariaLabel))
          ?.xFile;

  @override
  Widget build(BuildContext context) {
    return IconButton(
      icon: const Icon(MoshIcons.attach),
      tooltip: ariaLabel,
      onPressed: disabled ? null : () => _attach(context),
    );
  }
}
