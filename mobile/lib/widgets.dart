// 几个通用的小部件：应用图标、头像
import 'package:material_ui/material_ui.dart';

import 'main.dart';

/// 「声纹 V」：七根竖线，青 → 紫渐变（和电脑版应用图标一样）
class VocLogo extends StatelessWidget {
  const VocLogo({super.key, this.size = 64});
  final double size;

  @override
  Widget build(BuildContext context) => CustomPaint(size: Size.square(size), painter: _LogoPainter());
}

class _LogoPainter extends CustomPainter {
  @override
  void paint(Canvas canvas, Size s) {
    final r = RRect.fromRectAndRadius(Offset.zero & s, Radius.circular(s.width * 0.22));
    canvas.drawRRect(
      r,
      Paint()
        ..shader = const LinearGradient(begin: Alignment.topCenter, end: Alignment.bottomCenter, colors: [Color(0xFF1D2436), Color(0xFF0F121B)])
            .createShader(Offset.zero & s),
    );
    const heights = [0.30, 0.42, 0.56, 0.68, 0.56, 0.42, 0.30];
    const tops = [0.24, 0.26, 0.28, 0.30, 0.28, 0.26, 0.24];
    final w = s.width * 0.062, gap = s.width * 0.095, x0 = s.width / 2 - gap * 3;
    final paint = Paint()
      ..strokeWidth = w
      ..strokeCap = StrokeCap.round
      ..shader = const LinearGradient(colors: [VocColors.teal, VocColors.accent, VocColors.violet]).createShader(Offset.zero & s);
    for (var i = 0; i < 7; i++) {
      final x = x0 + gap * i;
      final y0 = s.height * tops[i] + w / 2;
      canvas.drawLine(Offset(x, y0), Offset(x, y0 + s.height * heights[i] - w), paint);
    }
  }

  @override
  bool shouldRepaint(covariant CustomPainter oldDelegate) => false;
}

/// 字母头像；说话时外圈亮青色
class Avatar extends StatelessWidget {
  const Avatar({super.key, required this.name, required this.id, this.size = 36, this.speaking = false});
  final String name;
  final int id;
  final double size;
  final bool speaking;

  static const _colors = [Color(0xFF6F7BFF), Color(0xFF3BE0C8), Color(0xFFC06BFF), Color(0xFFFF8FB1), Color(0xFFFFB454), Color(0xFF5CC8FF)];

  @override
  Widget build(BuildContext context) {
    final c = _colors[id % _colors.length];
    final letter = name.trim().isEmpty ? '?' : name.trim().characters.first.toUpperCase();
    return AnimatedContainer(
      duration: const Duration(milliseconds: 120),
      padding: const EdgeInsets.all(2),
      decoration: BoxDecoration(shape: BoxShape.circle, border: Border.all(color: speaking ? VocColors.teal : Colors.transparent, width: 2)),
      child: CircleAvatar(
        radius: size / 2,
        backgroundColor: c.withValues(alpha: 0.22),
        child: Text(letter, style: TextStyle(color: c, fontWeight: FontWeight.w600, fontSize: size * 0.42)),
      ),
    );
  }
}
