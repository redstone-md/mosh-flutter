import 'dart:typed_data';

import 'package:file_picker/file_picker.dart';
import 'package:image_picker_platform_interface/image_picker_platform_interface.dart'
    show XFile;

/// Supplies native picker results without opening a desktop dialog.
class TestFilePicker extends FilePickerPlatform {
  TestFilePicker(this.bytes, {this.size, this.name = 'screenshot.png'});
  final Uint8List bytes;
  final String name;

  /// The size the picker reports before the read; the bytes' own by default.
  final int? size;

  @override
  Future<FilePickerResult?> pickFiles({
    String? dialogTitle,
    String? initialDirectory,
    FileType type = FileType.any,
    List<String>? allowedExtensions,
    dynamic Function(FilePickerStatus)? onFileLoading,
    int compressionQuality = 0,
    bool allowMultiple = false,
    bool withData = false,
    bool withReadStream = false,
    bool lockParentWindow = false,
    bool readSequential = false,
    bool cancelUploadOnWindowBlur = true,
    AndroidSAFOptions? androidSafOptions,
  }) async =>
      FilePickerResult(
          [_PickedFile(bytes, name: name, size: size ?? bytes.length)]);
}

/// A picked file as the app reads it, held in memory: a real pick's [xFile]
/// reads its path, which the test has no file behind.
class _PickedFile extends PlatformFile {
  _PickedFile(this.data, {required super.name, required super.size});
  final Uint8List data;

  @override
  XFile get xFile => XFile.fromData(data, path: '/picked/$name', length: size);

  @override
  Future<Uint8List> readAsBytes() async => data;
}
