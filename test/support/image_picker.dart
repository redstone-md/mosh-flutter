import 'package:image_picker_platform_interface/image_picker_platform_interface.dart';

/// Supplies a gallery pick without the system photo picker. A null [file]
/// is the person closing the gallery without a choice.
class TestImagePicker extends ImagePickerPlatform {
  TestImagePicker(this.file);
  final XFile? file;

  /// What the last gallery request asked the platform for.
  MediaOptions? options;

  @override
  Future<List<XFile>> getMedia({required MediaOptions options}) async {
    this.options = options;
    final picked = file;
    return picked == null ? const [] : [picked];
  }
}
