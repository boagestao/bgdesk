import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_hbb/common/widgets/peer_card.dart';
import 'package:flutter_hbb/common/widgets/peer_thumbnail.dart';
import 'package:flutter_test/flutter_test.dart';

Widget _card(ImageProvider thumbnail, {String note = ''}) => MaterialApp(
      home: Center(
        child: SizedBox(
          width: 220,
          height: 140,
          child: Material(
            child: PeerThumbnailCard(
              thumbnail: thumbnail,
              fallbackColor: Colors.teal,
              platformIcon: const Icon(Icons.desktop_windows),
              online: const PeerOnlineDot(color: Colors.green),
              title: '1 926 111 962',
              name: 'maria@um-computador-com-um-nome-muito-comprido',
              note: note,
              action: const SizedBox(width: 28, height: 28),
            ),
          ),
        ),
      ),
    );

void main() {
  test('a replaced wallpaper is a different image for the cache', () {
    final file = File('peers/123.jpg');
    final old = PeerThumbnail(file, DateTime(2026, 1, 1));
    final same = PeerThumbnail(File('peers/123.jpg'), DateTime(2026, 1, 1));
    expect(old, same);
    expect(old.hashCode, same.hashCode);
    expect(old, isNot(PeerThumbnail(file, DateTime(2026, 1, 2))));
    expect(old, isNot(PeerThumbnail(File('peers/9.jpg'), old.modified)));
  });

  testWidgets('the wallpaper fills the tile behind the peer data',
      (tester) async {
    final bytes = await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      Canvas(recorder).drawPaint(Paint()..color = Colors.blue);
      final image = await recorder.endRecording().toImage(480, 270);
      return image.toByteData(format: ui.ImageByteFormat.png);
    });
    final thumbnail = MemoryImage(bytes!.buffer.asUint8List());
    await tester.pumpWidget(_card(thumbnail, note: 'Caixa 2'));
    await tester.runAsync(
        () => precacheImage(thumbnail, tester.element(find.byType(Image))));
    await tester.pump();
    expect(tester.getSize(find.byType(Image)), const Size(220, 140));
    final dot = tester.getRect(find.byType(PeerOnlineDot));
    final corner = tester.getTopLeft(find.byType(PeerThumbnailCard));
    expect(dot.topLeft - corner, const Offset(12, 12));
    expect(dot.size, const Size.square(12));
    expect(find.text('1 926 111 962'), findsOneWidget);
    expect(find.text('Caixa 2'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the text keeps its contrast on a white wallpaper',
      (tester) async {
    final white = await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      Canvas(recorder).drawPaint(Paint()..color = Colors.white);
      final image = await recorder.endRecording().toImage(48, 30);
      return image.toByteData(format: ui.ImageByteFormat.png);
    });
    final thumbnail = MemoryImage(white!.buffer.asUint8List());
    await tester.pumpWidget(const SizedBox());
    await tester.runAsync(
        () => precacheImage(thumbnail, tester.element(find.byType(SizedBox))));
    for (final note in ['', 'Caixa 2']) {
      await tester.pumpWidget(_card(thumbnail, note: note));
      await tester.pump();
      final card = tester.getRect(find.byType(PeerThumbnailCard));
      final title = tester.getRect(find.text('1 926 111 962'));
      final boundary = tester.renderObject<RenderRepaintBoundary>(find
          .ancestor(
              of: find.byType(PeerThumbnailCard),
              matching: find.byType(RepaintBoundary))
          .first);
      final origin = boundary.localToGlobal(Offset.zero);
      final pixels = await tester.runAsync(() async {
        final image = await boundary.toImage();
        return (image.width, await image.toByteData());
      });
      final (width, data) = pixels!;
      // The margin beside the first line: only the wallpaper and what covers it.
      final x = (card.left + 4 - origin.dx).round();
      final y = (title.top + 3 - origin.dy).round();
      final offset = (y * width + x) * 4;
      final background = Color.fromARGB(255, data!.getUint8(offset),
          data.getUint8(offset + 1), data.getUint8(offset + 2));
      final contrast = 1.05 / (background.computeLuminance() + 0.05);
      expect(contrast, greaterThan(4.5), reason: 'note: "$note"');
    }
  });

  testWidgets('an unreadable wallpaper still shows the peer', (tester) async {
    await tester.pumpWidget(
        _card(PeerThumbnail(File('missing/1.jpg'), DateTime(2026))));
    await tester
        .runAsync(() => Future.delayed(const Duration(milliseconds: 100)));
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(find.text('1 926 111 962'), findsOneWidget);
  });

  testWidgets('the menu button has no background over the wallpaper',
      (tester) async {
    await tester.pumpWidget(MaterialApp(
        home: Material(
            child: Builder(
                builder: (context) => build_more(context, onImage: true)))));
    expect(
        tester.widget<CircleAvatar>(find.byType(CircleAvatar)).backgroundColor,
        Colors.transparent);
    expect(
        tester.widget<Icon>(find.byIcon(Icons.more_vert)).color, Colors.white);
  });
}
