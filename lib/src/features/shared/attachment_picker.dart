import 'dart:convert' show base64Encode;
import 'dart:typed_data' show Uint8List;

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

/// Where the paperclip takes a file from: a phone asks, a desktop has only
/// [file].
enum _Source { media, file }

/// A file a native picker handed back, before its bytes are read, so a file
/// over the limit is rejected without loading it into RAM.
typedef _PendingFile = ({
  String name,
  int size,
  Future<Uint8List> Function() read
});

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
    this.maxBytes = 50 * 1024 * 1024,
  });

  final bool disabled;
  final String ariaLabel;
  final AttachmentPickedCallback onPick;
  final AttachmentPickErrorCallback onError;
  final int maxBytes;

  Future<void> _attach(BuildContext context) async {
    final source = MoshControl.touch(defaultTargetPlatform)
        ? await _askSource(context)
        : _Source.file;
    final pending = switch (source) {
      _Source.media => await _chooseMedia(),
      _Source.file => await _chooseFile(),
      null => null, // the sheet was closed
    };
    if (pending != null) await _ingest(pending);
  }

  Future<_Source?> _askSource(BuildContext context) {
    final l = AppLocalizations.of(context)!;
    return showMoshSheet<_Source>(context,
        title: l.attachmentSourceTitle,
        items: (choose) => [
              MoshMenuItem(
                  label: l.attachmentSourceMedia,
                  icon: MoshIcons.image,
                  onPressed: () => choose(_Source.media)),
              MoshMenuItem(
                  label: l.attachmentSourceFile,
                  icon: MoshIcons.file,
                  onPressed: () => choose(_Source.file)),
            ]);
  }

  /// The system gallery: PHPicker on iOS, which asks for no library access
  /// without full metadata and hands HEIC over as JPEG, and the Android Photo
  /// Picker, which the plugin uses below API 36 only when told to.
  static Future<_PendingFile?> _chooseMedia() async {
    final platform = ImagePickerPlatform.instance;
    if (platform is ImagePickerAndroid) platform.useAndroidPhotoPicker = true;
    final file = await ImagePicker().pickMedia(requestFullMetadata: false);
    if (file == null) return null; // cancelled
    return (name: file.name, size: await file.length(), read: file.readAsBytes);
  }

  Future<_PendingFile?> _chooseFile() async {
    final file =
        await FilePicker.pickFile(type: FileType.any, dialogTitle: ariaLabel);
    if (file == null) return null; // cancelled
    return (name: file.name, size: file.size, read: file.readAsBytes);
  }

  Future<void> _ingest(_PendingFile file) async {
    // Reject before reading bytes -- a 500 MB file is rejected without
    // loading it into RAM; both pickers report the size pre-read.
    if (file.size > maxBytes) {
      onError(AttachmentPickError.tooLarge);
      return;
    }
    final bytes = await file.read();
    final PickedAttachment? picked;
    try {
      picked = await ingestAttachment(
        bytes: bytes,
        fileName: file.name,
        maxBytes: maxBytes,
      );
    } on AttachmentPreviewException {
      onError(AttachmentPickError.previewUnavailable);
      return;
    }
    // Null only when the file outgrew the size the picker reported.
    if (picked != null) {
      onPick(picked);
    } else {
      onError(AttachmentPickError.tooLarge);
    }
  }

  @override
  Widget build(BuildContext context) {
    return IconButton(
      icon: const Icon(MoshIcons.attach),
      tooltip: ariaLabel,
      onPressed: disabled ? null : () => _attach(context),
    );
  }
}
