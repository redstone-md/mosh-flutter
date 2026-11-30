import 'dart:async' show Completer;
import 'dart:convert';
import 'dart:typed_data';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:image/image.dart' as img;
import 'package:image_picker_platform_interface/image_picker_platform_interface.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/shared/attachment_picker.dart';

import '../../support/file_picker.dart';
import '../../support/image_picker.dart';
import '../../support/pump.dart';

/// Mounts the paperclip with [files] and [gallery] in place of the native
/// pickers, recording every attachment and error it reports.
Future<({List<PickedAttachment> picked, List<AttachmentPickError> errors})>
    _pumpPaperclip(WidgetTester tester,
        {FilePickerPlatform? files,
        ImagePickerPlatform? gallery,
        int maxBytes = kAttachmentMaxBytes,
        void Function()? onDone}) async {
  final previousFiles = FilePickerPlatform.instance;
  final previousGallery = ImagePickerPlatform.instance;
  addTearDown(() {
    FilePickerPlatform.instance = previousFiles;
    ImagePickerPlatform.instance = previousGallery;
  });
  if (files != null) FilePickerPlatform.instance = files;
  if (gallery != null) ImagePickerPlatform.instance = gallery;
  final picked = <PickedAttachment>[];
  final errors = <AttachmentPickError>[];
  await pumpScreen(
      tester,
      Scaffold(
          body: AttachmentPicker(
        disabled: false,
        ariaLabel: 'Attach a file',
        maxBytes: maxBytes,
        onPick: (value) {
          picked.add(value);
          onDone?.call();
        },
        onError: (value) {
          errors.add(value);
          onDone?.call();
        },
      )));
  return (picked: picked, errors: errors);
}

final _phones =
    TargetPlatformVariant({TargetPlatform.android, TargetPlatform.iOS});

final _notes =
    TestFilePicker(Uint8List.fromList([104, 105]), name: 'notes.txt');

/// The desktop paperclip opens the file dialog at once, so ingest is driven
/// through it.
final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

void main() {
  testWidgets(
      'the paperclip forwards both previews and unchanged original bytes',
      (tester) async {
    final bytes =
        Uint8List.fromList(img.encodePng(img.Image(width: 640, height: 480)));
    late final Completer<void> completed;
    final result = await _pumpPaperclip(tester,
        files: TestFilePicker(bytes), onDone: () => completed.complete());
    await tester.runAsync(() async {
      completed = Completer<void>();
      await tester.tap(find.byIcon(MoshIcons.attach));
      // test-policy: timeout https://github.com/redstone-md/mosh-flutter/issues/56 -- retain the previous 2s ingest callback bound without polling
      await completed.future.timeout(const Duration(seconds: 2));
    });
    expect(result.errors, isEmpty, reason: 'valid image rejected');
    final picked = result.picked.single;
    expect(base64Decode(picked.dataBase64), bytes);
    expect(picked.thumbnailBase64!.length, lessThanOrEqualTo(2048));
    expect(img.decodeJpg(base64Decode(picked.previewBase64!))!.width, 320);
  }, variant: _desktop);

  testWidgets('the paperclip reports a bad preview and never sends the image',
      (tester) async {
    late final Completer<void> completed;
    final result = await _pumpPaperclip(tester,
        files: TestFilePicker(Uint8List.fromList([1, 2, 3])),
        onDone: () => completed.complete());
    await tester.runAsync(() async {
      completed = Completer<void>();
      await tester.tap(find.byIcon(MoshIcons.attach));
      // test-policy: timeout https://github.com/redstone-md/mosh-flutter/issues/56 -- retain the previous 2s ingest callback bound without polling
      await completed.future.timeout(const Duration(seconds: 2));
    });
    expect(result.picked, isEmpty, reason: 'unreadable image sent');
    expect(result.errors, [AttachmentPickError.previewUnavailable]);
    expect(tester.takeException(), isNull);
  }, variant: _desktop);

  // Regression (CodeAnt PR #10): a file that grew past the limit after the
  // picker sized it was dropped without a word.
  testWidgets('a file that outgrew its picked size is reported too large',
      (tester) async {
    final result = await _pumpPaperclip(tester,
        maxBytes: 8, files: TestFilePicker(Uint8List(16), size: 4));

    await tester.tap(find.byIcon(MoshIcons.attach));
    await tester.pump();

    expect(result.picked, isEmpty);
    expect(result.errors, [AttachmentPickError.tooLarge]);
  }, variant: _desktop);

  testWidgets('on a phone a gallery photo is attached with its previews',
      (tester) async {
    final bytes =
        Uint8List.fromList(img.encodePng(img.Image(width: 640, height: 480)));
    final gallery =
        TestImagePicker(XFile.fromData(bytes, path: '/tmp/photo.png'));
    late final Completer<void> done;
    final result = await _pumpPaperclip(tester,
        gallery: gallery, onDone: () => done.complete());

    // The paperclip is tapped, and the completer made, off the fake clock so
    // the pick and the isolate that draws the previews finish in real time;
    // the sheet's row still needs a frame, as it acts after one.
    await tester.runAsync(() async {
      done = Completer<void>();
      await tester.tap(find.byIcon(MoshIcons.attach));
    });
    await tester.pumpAndSettle();
    expect(find.text('File'), findsOneWidget);
    await tester.tap(find.text('Photo or video'));
    await tester.pump();
    await tester.runAsync(() => done.future);

    expect(result.errors, isEmpty);
    expect(result.picked.single.fileName, 'photo.png');
    expect(result.picked.single.previewBase64, isNotNull);
    // Without full metadata iOS opens PHPicker without asking for the library.
    expect(gallery.options!.imageOptions.requestFullMetadata, isFalse);
  }, variant: _phones);

  testWidgets('on a phone "File" opens the file dialog', (tester) async {
    final result = await _pumpPaperclip(tester, files: _notes);

    await tester.tap(find.byIcon(MoshIcons.attach));
    await tester.pumpAndSettle();
    await tester.tap(find.text('File'));
    await tester.pumpAndSettle();

    expect(result.picked.single.fileName, 'notes.txt');
  }, variant: _phones);

  testWidgets('on a desktop the paperclip opens the file dialog at once',
      (tester) async {
    final result = await _pumpPaperclip(tester, files: _notes);

    await tester.tap(find.byIcon(MoshIcons.attach));
    await tester.pumpAndSettle();

    expect(find.text('Photo or video'), findsNothing);
    expect(result.picked.single.fileName, 'notes.txt');
  }, variant: TargetPlatformVariant.desktop());

  testWidgets('a gallery video over the limit is reported too large',
      (tester) async {
    final result = await _pumpPaperclip(tester,
        maxBytes: 8,
        gallery: TestImagePicker(
            XFile.fromData(Uint8List(16), path: '/tmp/clip.mov')));

    await tester.tap(find.byIcon(MoshIcons.attach));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Photo or video'));
    await tester.pumpAndSettle();

    expect(result.picked, isEmpty);
    expect(result.errors, [AttachmentPickError.tooLarge]);
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  testWidgets('closing the sheet or the gallery attaches nothing',
      (tester) async {
    final result = await _pumpPaperclip(tester, gallery: TestImagePicker(null));

    await tester.tap(find.byIcon(MoshIcons.attach));
    await tester.pumpAndSettle();
    await tester.tapAt(const Offset(8, 8));
    await tester.pumpAndSettle();
    expect(find.text('Photo or video'), findsNothing);

    await tester.tap(find.byIcon(MoshIcons.attach));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Photo or video'));
    await tester.pumpAndSettle();

    expect(result.picked, isEmpty);
    expect(result.errors, isEmpty);
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  testWidgets('on Android the gallery is the system Photo Picker',
      (tester) async {
    final gallery = TestAndroidImagePicker();
    await _pumpPaperclip(tester, gallery: gallery);

    await tester.tap(find.byIcon(MoshIcons.attach));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Photo or video'));
    await tester.pumpAndSettle();

    // Below API 36 the plugin otherwise opens the documents picker.
    expect(gallery.usedPhotoPicker, isTrue);
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));

  // Regression (CodeAnt PR #226): a file that grew after it was sized was
  // read whole before the limit refused it.
  test('a file growing while it is read stops at the limit', () async {
    final file = _GrowingFile();
    final errors = <AttachmentPickError>[];

    await attachFile(file,
        maxBytes: 8, onAttach: (_) => fail('attached'), onError: errors.add);

    expect(errors, [AttachmentPickError.tooLarge]);
    expect(file.chunksRead, 3);
  });
}

/// Sized as empty, then reads four bytes at a time without end.
class _GrowingFile extends XFile {
  _GrowingFile() : super('/picked/growing.bin');
  int chunksRead = 0;

  @override
  Future<int> length() async => 0;

  @override
  Stream<Uint8List> openRead([int? start, int? end]) async* {
    while (true) {
      chunksRead++;
      yield Uint8List(4);
    }
  }
}
