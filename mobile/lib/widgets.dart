// 几个通用的小部件：应用图标、头像
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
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

/// 音量滑块按人耳感觉走（和电脑版 theme.rs 的 gain_to_pos / pos_to_gain 一样）：正中 = 100%，右端 = 200%
double gainToPos(double g) => g <= 1 ? 0.5 * math.sqrt(math.max(g, 0)) : 0.5 + 0.5 * math.min(math.log(g) / math.ln2, 1);
double posToGain(double p) {
  final x = p.clamp(0.0, 1.0);
  return x <= 0.5 ? 4 * x * x : math.pow(2, 2 * x - 1).toDouble();
}

/// 一条音量滑块（0～200%，第 109 项）：拖的时候 save = false，松手再存；靠近 100% 时吸住
class VolumeRow extends StatelessWidget {
  const VolumeRow({super.key, required this.label, required this.gain, required this.onChanged});
  final String label;
  final double gain;
  final void Function(double gain, bool save) onChanged;

  @override
  Widget build(BuildContext context) {
    double snap(double p) => (p - 0.5).abs() < 0.02 ? 1.0 : posToGain(p);
    final percent = '${(gain * 100).round()}%';
    return Row(children: [
      SizedBox(width: 92, child: Text(label, style: const TextStyle(fontSize: 14))),
      Expanded(
        child: Slider(
          value: gainToPos(gain).clamp(0.0, 1.0),
          semanticFormatterCallback: (p) => '${(snap(p) * 100).round()}%',
          onChanged: (p) => onChanged(snap(p), false),
          onChangeEnd: (p) => onChanged(snap(p), true),
        ),
      ),
      SizedBox(width: 48, child: Text(percent, textAlign: TextAlign.end, style: const TextStyle(color: VocColors.dim, fontSize: 13))),
    ]);
  }
}

/// 麦克风实时电平条（-80～0 dB），白线 = 超过它就算在说话（第 109 项）
class LevelMeter extends StatelessWidget {
  const LevelMeter({super.key});

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
        // 一直在动，不让读屏软件跟着念；画在自己的图层里，不带着整页重画
        child: RepaintBoundary(
          child: SizedBox(height: 18, width: double.infinity, child: CustomPaint(painter: _LevelPainter(voc.level))),
        ),
      );
}

class _LevelPainter extends CustomPainter {
  _LevelPainter(this.level) : super(repaint: level);
  final ValueListenable<(double, double)> level;

  @override
  void paint(Canvas canvas, Size size) {
    double pos(double db) => ((db + 80) / 80).clamp(0.0, 1.0);
    final (db, line) = level.value;
    void bar(double w, Color c) {
      if (w <= 0) return;
      canvas.drawRRect(RRect.fromLTRBR(0, size.height / 2 - 4, w, size.height / 2 + 4, const Radius.circular(4)), Paint()..color = c);
    }

    bar(size.width, VocColors.bg);
    bar(size.width * pos(db), db >= line ? VocColors.teal : VocColors.dim);
    canvas.drawRect(Rect.fromLTWH((size.width - 2) * pos(line), 0, 2, size.height), Paint()..color = Colors.white);
  }

  @override
  bool shouldRepaint(_LevelPainter old) => old.level != level;
}

/// 名字颜色（第 98-79 项，和电脑版深色主题同一组 12 种）
Color? nameColor(int? i) {
  const p = [0xFFF2777A, 0xFFF99157, 0xFFFFCC66, 0xFF99CC99, 0xFF66CCCC, 0xFF6699CC, 0xFFCC99CC, 0xFFE8A0BF, 0xFFB5BD68, 0xFF81A2BE, 0xFFDE935F, 0xFFA3BE8C];
  if (i == null || i < 0 || i >= p.length) return null;
  return Color(p[i]);
}
