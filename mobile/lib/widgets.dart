// 几个通用的小部件：应用图标、头像
import 'dart:typed_data';

import 'dart:ui' as ui;

import 'package:material_ui/material_ui.dart';

import 'main.dart';

/// 「声纹 V」：深色圆角底板上七根竖线沿 V 字排开，青 → 蓝紫 → 紫（和电脑版应用图标同一套比例，120 网格）
class VocLogo extends StatelessWidget {
  const VocLogo({super.key, this.size = 64});
  final double size;

  @override
  Widget build(BuildContext context) => CustomPaint(size: Size.square(size), painter: _LogoPainter());
}

class _LogoPainter extends CustomPainter {
  static const _lens = [40.0, 30.0, 36.0, 28.0, 36.0, 30.0, 40.0];

  @override
  void paint(Canvas canvas, Size size) {
    final s = size.width / 120;
    final rect = Offset.zero & size;
    canvas.drawRRect(
      RRect.fromRectAndRadius(rect, Radius.circular(28 * s)),
      Paint()..shader = const LinearGradient(begin: Alignment.topCenter, end: Alignment.bottomCenter, colors: [Color(0xFF1D2436), Color(0xFF0F121B)]).createShader(rect),
    );
    final bars = Paint()
      ..shader = ui.Gradient.linear(Offset(20 * s, 14 * s), Offset(100 * s, 104 * s), const [VocColors.teal, VocColors.accent, VocColors.violet], const [0, 0.55, 1]);
    for (var i = 0; i < 7; i++) {
      final cy = 43 + (3 - (i - 3).abs()) * 13.5;
      final x = 21.5 + i * 12.6;
      final r = Rect.fromLTWH(x * s, (cy - _lens[i] / 2) * s, 7.4 * s, _lens[i] * s);
      canvas.drawRRect(RRect.fromRectAndRadius(r, Radius.circular(3.7 * s)), bars);
    }
  }

  @override
  bool shouldRepaint(covariant CustomPainter oldDelegate) => false;
}

/// 字母头像；说话时外圈亮青色
class Avatar extends StatelessWidget {
  const Avatar({super.key, required this.name, required this.id, this.size = 36, this.speaking = false, this.image, this.status});
  final String name;
  final int id;
  final double size;
  final bool speaking;

  /// 头像图片（第 104 项，端到端收到的）；没有就显示首字
  final Uint8List? image;

  /// 0 在线 / 1 离开 / 2 勿扰；null = 不显示小圆点
  final int? status;

  static const _colors = [Color(0xFF6F7BFF), Color(0xFF3BE0C8), Color(0xFFC06BFF), Color(0xFFFF8FB1), Color(0xFFFFB454), Color(0xFF5CC8FF)];

  @override
  Widget build(BuildContext context) {
    final c = _colors[id % _colors.length];
    final letter = name.trim().isEmpty ? '?' : name.trim().characters.first.toUpperCase();
    return AnimatedContainer(
      duration: const Duration(milliseconds: 120),
      padding: const EdgeInsets.all(2),
      decoration: BoxDecoration(shape: BoxShape.circle, border: Border.all(color: speaking ? VocColors.teal : Colors.transparent, width: 2)),
      child: Stack(clipBehavior: Clip.none, children: [
        CircleAvatar(
          radius: size / 2,
          backgroundColor: c.withValues(alpha: 0.22),
          backgroundImage: image == null ? null : MemoryImage(image!),
          child: image == null ? Text(letter, style: TextStyle(color: c, fontWeight: FontWeight.w600, fontSize: size * 0.42)) : null,
        ),
        if (status != null)
          Positioned(
            right: -1,
            bottom: -1,
            child: Container(
              width: size * 0.32,
              height: size * 0.32,
              decoration: BoxDecoration(
                shape: BoxShape.circle,
                color: switch (status) { 1 => const Color(0xFFFFB454), 2 => VocColors.danger, _ => const Color(0xFF3BD67A) },
                border: Border.all(color: VocColors.bg, width: 2),
              ),
            ),
          ),
      ]),
    );
  }
}

/// 名字颜色（第 98-79 项，和电脑版深色主题同一组 12 种）
Color? nameColor(int? i) {
  const p = [0xFFF2777A, 0xFFF99157, 0xFFFFCC66, 0xFF99CC99, 0xFF66CCCC, 0xFF6699CC, 0xFFCC99CC, 0xFFE8A0BF, 0xFFB5BD68, 0xFF81A2BE, 0xFFDE935F, 0xFFA3BE8C];
  if (i == null || i < 0 || i >= p.length) return null;
  return Color(p[i]);
}
