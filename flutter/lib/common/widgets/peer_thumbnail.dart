import 'dart:io';

import 'package:flutter/material.dart';

import '../../models/platform_model.dart';

/// Wallpaper sent by the peer in its last remote session. The file keeps its name when the
/// wallpaper changes, so the modification time is what separates the images in the cache.
class PeerThumbnail extends FileImage {
  final DateTime modified;

  const PeerThumbnail(super.file, this.modified);

  static PeerThumbnail? of(String peerId) {
    final path = bind.mainGetPeerThumbnail(id: peerId);
    if (path.isEmpty) return null;
    final file = File(path);
    return PeerThumbnail(file, file.statSync().modified);
  }

  @override
  bool operator ==(Object other) =>
      other is PeerThumbnail &&
      other.file.path == file.path &&
      other.modified == modified;

  @override
  int get hashCode => Object.hash(file.path, modified);
}

/// Distance of the online state and the platform icon from the edges of the tile.
const _margin = 12.0;

/// Online state of a big tile; the outline separates it from any color behind it.
class PeerOnlineDot extends StatelessWidget {
  static const size = 12.0;
  final Color color;

  const PeerOnlineDot({super.key, required this.color});

  @override
  Widget build(BuildContext context) => Container(
        width: size,
        height: size,
        decoration: BoxDecoration(
          color: color,
          shape: BoxShape.circle,
          border: Border.all(color: Colors.white, width: 1.5),
        ),
      );
}

/// Content of a big tile: the wallpaper of the peer, or its color and platform until it sends one,
/// fills the tile. The peer is identified on top of it, always in the same places.
class PeerThumbnailCard extends StatelessWidget {
  final ImageProvider? thumbnail;
  final Color color;
  final Widget Function(double size) platformIcon;
  final Widget online;
  final String title;
  final String name;
  final String note;
  final Widget action;

  const PeerThumbnailCard({
    super.key,
    required this.thumbnail,
    required this.color,
    required this.platformIcon,
    required this.online,
    required this.title,
    required this.name,
    required this.note,
    required this.action,
  });

  @override
  Widget build(BuildContext context) {
    final thumbnail = this.thumbnail;
    final placeholder = ColoredBox(
      color: color,
      child: Align(
        // The middle of what the panel leaves visible.
        alignment: const Alignment(0, -0.5),
        child: ExcludeSemantics(child: platformIcon(56)),
      ),
    );
    return Stack(
      fit: StackFit.expand,
      children: [
        if (thumbnail == null)
          placeholder
        else ...[
          ColoredBox(color: color),
          Image(
            image: thumbnail,
            fit: BoxFit.cover,
            gaplessPlayback: true,
            excludeFromSemantics: true,
            errorBuilder: (_, __, ___) => placeholder,
          ),
        ],
        Positioned(top: _margin, left: _margin, child: online),
        Positioned(
          left: 0,
          right: 0,
          bottom: 0,
          child: Container(
            padding: const EdgeInsets.fromLTRB(_margin, 5, 8, 5),
            // 75% black: the text must stay readable on a white wallpaper.
            color: const Color(0xBF000000),
            child: Row(
              children: [
                platformIcon(24),
                const SizedBox(width: 8),
                Expanded(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      _text(title, Colors.white, 14, FontWeight.w500),
                      if (name.isNotEmpty) _text(name, Colors.white, 12),
                      if (note.isNotEmpty) _text(note, Colors.white, 10),
                    ],
                  ),
                ),
                action,
              ],
            ),
          ),
        ),
      ],
    );
  }

  Widget _text(String text, Color color, double size, [FontWeight? weight]) =>
      Tooltip(
        message: text,
        waitDuration: const Duration(seconds: 1),
        child: Text(
          text,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(
              color: color, fontSize: size, height: 1.2, fontWeight: weight),
        ),
      );
}
