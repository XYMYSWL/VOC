// VOC 自己的图标（第 99-1 项）：和电脑版同一套图形（icon_data.dart 是生成的），样式跟着主题走：线条 / 双色 / 实心。
import 'package:material_ui/material_ui.dart';

import 'icon_data.dart';
import 'look.dart';
import 'themes.dart';

export 'icon_data.dart';

/// 一个图标。颜色默认跟着旁边的文字（IconTheme）
class Ic extends StatelessWidget {
  const Ic(this.icon, {super.key, this.size, this.color, this.solid = false});
  final VocIcons icon;
  final double? size;
  final Color? color;

  /// 一律用实心（红色的挂断）
  final bool solid;

  @override
  Widget build(BuildContext context) {
    final it = IconTheme.of(context);
    final s = size ?? it.size ?? 22;
    return ExcludeSemantics(
      child: CustomPaint(size: Size.square(s), painter: _IcPainter(icon, color ?? it.color ?? context.c.text, solid ? IconStyle.solid : context.look.theme.icon)),
    );
  }
}

/// 图标按钮：有名字（长按显示、读屏软件会念），至少 44 高
class IcButton extends StatelessWidget {
  const IcButton(this.icon, {super.key, required this.tip, required this.onTap, this.color, this.size = 22});
  final VocIcons icon;
  final String tip;
  final VoidCallback? onTap;
  final Color? color;
  final double size;

  @override
  Widget build(BuildContext context) => IconButton(tooltip: tip, onPressed: onTap, icon: Ic(icon, size: size, color: onTap == null ? context.c.faint.withValues(alpha: 0.5) : color));
}

class _Paths {
  _Paths(VocIcons i)
      : o = _path(i.o),
        f = i.f.isEmpty ? null : (_path(i.f == '=' ? i.o : i.f)..fillType = PathFillType.evenOdd),
        d = i.d.isEmpty ? null : _path(i.d);
  final Path o;
  final Path? f, d;

  static final _all = <VocIcons, _Paths>{};
  static _Paths of(VocIcons i) => _all[i] ??= _Paths(i);

  /// 只有绝对坐标的 M / L / C / Z（生成的时候换算好了）
  static Path _path(String s) {
    final t = s.split(' ');
    final p = Path();
    var i = 0;
    double n() => double.parse(t[i++]);
    while (i < t.length) {
      switch (t[i++]) {
        case 'M':
          p.moveTo(n(), n());
        case 'L':
          p.lineTo(n(), n());
        case 'C':
          p.cubicTo(n(), n(), n(), n(), n(), n());
        case 'Z':
          p.close();
      }
    }
    return p;
  }
}

class _IcPainter extends CustomPainter {
  const _IcPainter(this.icon, this.color, this.style);
  final VocIcons icon;
  final Color color;
  final IconStyle style;

  // 和电脑版 icons.rs 的 render 一样的画法
  @override
  void paint(Canvas canvas, Size size) {
    final p = _Paths.of(icon);
    final s = size.shortestSide / 24;
    final sw = 1.75 < 1.25 / s ? 1.25 / s : 1.75; // 小尺寸时保证够粗
    final solid = style == IconStyle.solid;
    Paint stroke(double w) => Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = w
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round
      ..color = color;
    final detail = icon.dotted ? sw * 1.35 : sw;
    // 要挖空（实心的细节、「关」的缝）时先画在单独一层上
    final layer = icon.x || (solid && p.d != null);
    canvas.save();
    canvas.translate((size.width - 24 * s) / 2, (size.height - 24 * s) / 2);
    canvas.scale(s);
    if (layer) canvas.saveLayer(const Rect.fromLTWH(0, 0, 24, 24), Paint());
    if (p.f != null && style != IconStyle.line) {
      canvas.drawPath(p.f!, Paint()..color = solid ? color : color.withValues(alpha: color.a * 0.22));
    }
    canvas.drawPath(p.o, stroke(icon.dots ? sw * 1.6 : sw));
    if (p.d != null) canvas.drawPath(p.d!, solid ? (stroke(detail)..blendMode = BlendMode.clear) : stroke(detail));
    if (icon.x) {
      const a = Offset(4.25, 4.25), b = Offset(19.75, 19.75);
      canvas.drawLine(a, b, stroke(sw + 3.2)..blendMode = BlendMode.clear);
      canvas.drawLine(a, b, stroke(sw));
    }
    if (layer) canvas.restore();
    canvas.restore();
  }

  @override
  bool shouldRepaint(_IcPainter old) => old.icon != icon || old.color != color || old.style != style;
}
