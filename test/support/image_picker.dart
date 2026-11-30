import 'package:image_picker_android/image_picker_android.dart';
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

/// The Android implementation with its host call replaced: records whether
/// the gallery was asked to open the system Photo Picker.
class TestAndroidImagePicker extends ImagePickerAndroid {
  bool? usedPhotoPicker;

  @override
  Future<List<XFile>> getMedia({required MediaOptions options}) async {
    usedPhotoPicker = useAndroidPhotoPicker;
    return const [];
  }
}
