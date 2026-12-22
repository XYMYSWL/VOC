// 几个通用的小部件：应用图标、头像、说话的条、提示条、设置分组、分段按钮、音量
import 'dart:convert';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'icons.dart';
import 'look.dart';
import 'main.dart';
import 'native.dart';
import 'strings.dart';
import 'themes.dart';

/// 读 voc 状态的部件都继承它：状态一变自己重画。
/// 写成 const 的普通部件不会跟着上层重画，会停在旧样子
abstract class VocView extends StatefulWidget {
  const VocView({super.key});

  Widget build(BuildContext context);

  @override
  State<VocView> createState() => _VocViewState();
}

class _VocViewState extends State<VocView> {
  void _changed() => setState(() {});

  @override
  void initState() {
    super.initState();
    voc.addListener(_changed);
  }

  @override
  void dispose() {
    voc.removeListener(_changed);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.build(context);
}

/// 横排放不放得下：字越大、地方越窄就越「挤」，挤的时候改成上下排
bool tight(BuildContext context, double width) => width / MediaQuery.textScalerOf(context).scale(1) < 260;

/// 一行放得下就原样，放不下缩小一点，不出省略号（按钮、标签上的短字用）
class FitText extends StatelessWidget {
  const FitText(this.text, {super.key, this.style});
  final String text;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) => FittedBox(fit: BoxFit.scaleDown, child: Text(text, maxLines: 1, style: style));
}

/// 几个按钮平分一行；挤的时候一行一个
class ButtonsRow extends StatelessWidget {
  const ButtonsRow({super.key, required this.children});
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, box) {
        final down = tight(context, box.maxWidth);
        return Flex(
          direction: down ? Axis.vertical : Axis.horizontal,
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: down ? CrossAxisAlignment.stretch : CrossAxisAlignment.center,
          children: [
            for (final (i, w) in children.indexed) ...[
              if (i > 0) const SizedBox.square(dimension: 10),
              down ? w : Expanded(child: w),
            ],
          ],
        );
      });
}

/// 「声纹 V」：深色圆角底板上七根竖线沿 V 字排开，青 → 蓝紫 → 紫（和电脑版应用图标同一套比例，120 网格）。
/// 颜色是商标色，不跟主题变
class VocLogo extends StatelessWidget {
  const VocLogo({super.key, this.size = 64});
  final double size;

  @override
  Widget build(BuildContext context) => ExcludeSemantics(child: CustomPaint(size: Size.square(size), painter: _LogoPainter()));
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
    final bars = Paint()..shader = ui.Gradient.linear(Offset(20 * s, 14 * s), Offset(100 * s, 104 * s), const [Color(0xFF3BE0C8), Color(0xFF6F7BFF), Color(0xFFC06BFF)], const [0, 0.55, 1]);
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

/// 头像：自选的图片，或名字里最认得出人的那个字。说话时按主题突出，离开 / 勿扰在角上有不同形状的标记。
/// 说话的圈画在头像外面，不占位置
class Avatar extends StatelessWidget {
  const Avatar({super.key, required this.name, this.user, this.size = 36, this.speaking = false, this.badge = true, this.back});

  /// 在线的人（有颜色、图片、状态）；走了的人只有名字
  final Member? user;
  final String name;
  final double size;
  final bool speaking, badge;

  /// 头像后面的底色：状态标记的描边用
  final Color? back;

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    final bytes = user == null ? null : voc.avatarOf(user!);
    final hue = (user?.hue ?? nameHue(utf8.encode(name))) % c.ava.length;
    final radius = look.avaRadius(size);
    final invert = speaking && bytes == null && look.theme.speak == SpeakStyle.invert;
    final status = badge && size >= 28 ? (user?.status ?? 0) : 0;
    final d = (size * 0.24).clamp(11.0, 22.0);
    final letter = ColoredBox(
      color: invert ? c.accent : c.ava[hue],
      child: Center(
        child: Text(
          avatarLetter(name),
          textScaler: TextScaler.noScaling,
          style: TextStyle(color: invert ? c.on : c.avaInk, fontWeight: FontWeight.w700, fontSize: size * (size < 28 ? 0.52 : 0.42), height: 1.15),
        ),
      ),
    );
    return ExcludeSemantics(
      child: TweenAnimationBuilder<double>(
        tween: Tween(end: speaking ? 1 : 0),
        duration: const Duration(milliseconds: 120),
        builder: (_, v, child) => CustomPaint(painter: v == 0 ? null : _RingPainter(look, radius.topLeft.x, size, v), child: child),
        child: SizedBox.square(
          dimension: size,
          child: Stack(clipBehavior: Clip.none, fit: StackFit.expand, children: [
            ClipRRect(
              borderRadius: radius,
              child: bytes == null ? letter : Image.memory(bytes, fit: BoxFit.cover, gaplessPlayback: true, cacheWidth: (size * 3).round(), errorBuilder: (_, _, _) => letter),
            ),
            if (status != 0)
              Positioned(
                right: -d * 0.22,
                bottom: -d * 0.22,
                child: CustomPaint(size: Size.square(d), painter: _StatusPainter(status == 2, c, back ?? c.bg)),
              ),
          ]),
        ),
      ),
    );
  }
}

/// 说话的圈：和头像同样的形状，中间留一道缝
class _RingPainter extends CustomPainter {
  _RingPainter(this.look, this.radius, this.size, this.v);
  final Look look;
  final double radius, size, v;

  @override
  void paint(Canvas canvas, Size s) {
    final small = size < 36;
    final gap = small ? 2.0 : 3.0, w = small ? 2.0 : 3.0;
    void ring(double gap, double w, Color color) => canvas.drawRRect(
          RRect.fromRectAndRadius((Offset.zero & s).inflate(gap + w / 2), Radius.circular(radius + gap + w / 2)),
          Paint()
            ..style = PaintingStyle.stroke
            ..strokeWidth = w
            ..color = color.withValues(alpha: color.a * v),
        );
    if (look.theme.speak == SpeakStyle.halo) ring(gap + w, small ? 2.5 : 5, look.c.speakSoft);
    ring(gap, w, look.c.speak);
  }

  @override
  bool shouldRepaint(_RingPainter o) => o.look != look || o.v != v || o.size != size || o.radius != radius;
}

/// 离开 = 月亮，勿扰 = 横杠：不只靠颜色分（第 110-C-4 条）
class _StatusPainter extends CustomPainter {
  _StatusPainter(this.dnd, this.c, this.back);
  final bool dnd;
  final Pal c;
  final Color back;

  @override
  void paint(Canvas canvas, Size size) {
    final d = size.width, m = size.center(Offset.zero);
    Paint p(Color x) => Paint()..color = x;
    canvas.drawCircle(m, d / 2 + (d * 0.16).clamp(1.5, 3.0), p(back));
    canvas.drawCircle(m, d / 2, p(dnd ? c.bad : c.warn));
    if (dnd) {
      canvas.drawRRect(RRect.fromRectAndRadius(Rect.fromCenter(center: m, width: d * 0.58, height: d * 0.19), Radius.circular(d * 0.1)), p(back));
    } else {
      canvas.drawCircle(m + Offset(-0.03 * d, 0.03 * d), d * 0.33, p(back));
      canvas.drawCircle(m + Offset(0.13 * d, -0.13 * d), d * 0.27, p(c.warn));
    }
  }

  @override
  bool shouldRepaint(_StatusPainter o) => o.dnd != dnd || o.c != c || o.back != back;
}

/// 有人说话时跳动的几根条（系统里开了「减少动画」就不动）
class SpeakBars extends StatefulWidget {
  const SpeakBars({super.key, required this.on});
  final bool on;

  @override
  State<SpeakBars> createState() => _SpeakBarsState();
}

class _SpeakBarsState extends State<SpeakBars> with SingleTickerProviderStateMixin {
  late final _a = AnimationController(vsync: this, duration: const Duration(seconds: 8));

  void _sync() {
    final move = widget.on && !MediaQuery.disableAnimationsOf(context);
    if (move && !_a.isAnimating) _a.repeat();
    if (!move) _a.stop();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(SpeakBars old) {
    super.didUpdateWidget(old);
    _sync();
  }

  @override
  void dispose() {
    _a.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
        child: RepaintBoundary(child: CustomPaint(size: const Size(26, 18), painter: _BarsPainter(_a, widget.on, widget.on ? context.c.speak : context.c.faint))),
      );
}

class _BarsPainter extends CustomPainter {
  _BarsPainter(this.t, this.on, this.color) : super(repaint: t);
  final Animation<double> t;
  final bool on;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    const h = [5.0, 10.0, 14.0, 8.0, 12.0, 6.0];
    final p = Paint()..color = color;
    for (var i = 0; i < 6; i++) {
      // 8 秒一圈，正好整数个周期，接得上
      final k = on ? 0.62 + 0.38 * math.sin(t.value * 2 * math.pi * 8 + 1.9 * i) : 0.4;
      final r = Rect.fromCenter(center: Offset(1.75 + i * 4.5, size.height / 2), width: 2.5, height: math.max(2.5, h[i] * k * 1.2));
      canvas.drawRRect(RRect.fromRectAndRadius(r, const Radius.circular(1.25)), p);
    }
  }

  @override
  bool shouldRepaint(_BarsPainter o) => o.on != on || o.color != color;
}

/// 未读数
class Count extends StatelessWidget {
  const Count(this.n, {super.key});
  final int n;

  @override
  Widget build(BuildContext context) => Container(
        constraints: const BoxConstraints(minWidth: 18),
        height: 18,
        padding: const EdgeInsets.symmetric(horizontal: 5),
        alignment: Alignment.center,
        decoration: BoxDecoration(color: context.c.badFill, borderRadius: BorderRadius.circular(9)),
        child: Text(n > 99 ? '99+' : '$n', textScaler: TextScaler.noScaling, style: const TextStyle(color: Colors.white, fontSize: F.tab, fontWeight: FontWeight.w700, height: 1.1)),
      );
}

/// 一页的骨架：顶栏、内容、底栏。浮起的主题在几块之间露出底色
class Frame extends StatelessWidget {
  const Frame({super.key, required this.top, required this.body, this.bottom});
  final Widget top, body;
  final Widget? bottom;

  @override
  Widget build(BuildContext context) {
    final look = context.look;
    return AnnotatedRegion<SystemUiOverlayStyle>(
      value: look.overlay,
      child: Scaffold(
        body: Column(children: [
          top,
          SizedBox(height: look.gap),
          Expanded(child: ColoredBox(color: look.c.bg, child: SafeArea(top: false, bottom: bottom == null, child: body))),
          if (bottom != null) ...[SizedBox(height: look.gap), bottom!],
        ]),
      ),
    );
  }
}

/// 顶栏：用侧栏的颜色（墨松是深绿、钴蓝是整块蓝）
class TopBar extends StatelessWidget {
  const TopBar({super.key, required this.title, this.sub, this.lead, this.actions = const []});
  final String title;
  final String? sub;
  final Widget? lead;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    return Container(
      decoration: BoxDecoration(color: c.side, border: look.lined ? Border(bottom: BorderSide(color: c.line)) : null),
      child: SafeArea(
        bottom: false,
        child: IconTheme.merge(
          data: IconThemeData(color: c.sideText),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 56),
            child: Padding(
              padding: EdgeInsets.only(left: lead is IcButton ? 4 : 14, right: actions.isEmpty ? 14 : 4),
              child: Row(children: [
                if (lead != null) ...[lead!, SizedBox(width: lead is IcButton ? 4 : 12)],
                Expanded(
                  child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Semantics(
                      header: true,
                      child: Text(title, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: c.sideText, fontSize: F.h2, fontWeight: FontWeight.w700, height: 1.3)),
                    ),
                    if (sub != null) Text(sub!, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(color: c.sideDim, fontSize: F.tab, height: 1.3)),
                  ]),
                ),
                ...actions,
              ]),
            ),
          ),
        ),
      ),
    );
  }
}

enum StripKind { info, warn, bad }

/// 页面顶上的一条提示：图标、一句话、一个按钮
class Strip extends StatelessWidget {
  const Strip({super.key, required this.icon, required this.text, this.kind = StripKind.info, this.action, this.onTap, this.onClose, this.busy = false, this.margin = const EdgeInsets.fromLTRB(10, 8, 10, 0)});
  final VocIcons icon;
  final String text;
  final StripKind kind;
  final String? action;
  final VoidCallback? onTap;

  /// 最右边的 ×：不理它，收起来
  final VoidCallback? onClose;

  /// 左边转圈（正在重连）
  final bool busy;
  final EdgeInsets margin;

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    final (bg, fg) = switch (kind) { StripKind.info => (c.soft, c.text), StripKind.warn => (c.warnSoft, c.warnText), StripKind.bad => (c.badSoft, c.badText) };
    return Padding(
      padding: margin,
      child: Material(
        color: bg,
        borderRadius: look.rCtl,
        child: Padding(
          padding: EdgeInsets.fromLTRB(12, 4, action == null ? 12 : 2, 4),
          child: LayoutBuilder(builder: (context, box) {
            // 屏幕窄、字又放得大：按钮排到下一行，不把字挤成一长条
            final below = action != null && box.maxWidth < MediaQuery.textScalerOf(context).scale(210);
            final button = action == null
                ? null
                : TextButton(
                    onPressed: onTap,
                    style: TextButton.styleFrom(foregroundColor: kind == StripKind.info ? c.accentText : fg, textStyle: context.btn(F.small, FontWeight.w700)),
                    child: Text(action!),
                  );
            final row = ConstrainedBox(
              constraints: const BoxConstraints(minHeight: 40),
              child: Row(children: [
                if (busy) SizedBox.square(dimension: 18, child: CircularProgressIndicator(strokeWidth: 2, color: fg)) else Ic(icon, size: 20, color: fg),
                const SizedBox(width: 10),
                Expanded(
                  child: Padding(padding: const EdgeInsets.symmetric(vertical: 6), child: Text(text, style: TextStyle(color: fg, fontSize: F.small, height: 1.35))),
                ),
                if (button != null && !below) button,
                if (onClose != null)
                  Semantics(
                    button: true,
                    label: t('close'),
                    excludeSemantics: true,
                    child: InkResponse(onTap: onClose, radius: 22, child: SizedBox.square(dimension: 40, child: Center(child: Ic(VocIcons.close, size: 18, color: fg)))),
                  ),
              ]),
            );
            return below ? Column(crossAxisAlignment: CrossAxisAlignment.end, children: [row, button!]) : row;
          }),
        ),
      ),
    );
  }
}

/// 设置里的一组：小标题 + 一张卡片，行之间一条细线
class Section extends StatelessWidget {
  const Section({super.key, required this.title, required this.children});
  final String title;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    return Padding(
      padding: const EdgeInsets.fromLTRB(14, 18, 14, 0),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(4, 0, 4, 8),
          child: Semantics(header: true, child: Text(title, style: TextStyle(color: c.dim, fontSize: F.small, fontWeight: FontWeight.w600))),
        ),
        DecoratedBox(
          decoration: look.card(),
          child: Material(
            type: MaterialType.transparency,
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              for (final (i, w) in children.indexed) ...[if (i > 0) Divider(height: 1, thickness: 1, indent: 14, endIndent: 14, color: c.line), w],
            ]),
          ),
        ),
      ]),
    );
  }
}

/// 设置里的一行：标题、说明、右边的控件；below 放在下面占满一行
class SetRow extends StatelessWidget {
  const SetRow({super.key, this.icon, required this.title, this.sub, this.trailing, this.onTap, this.below, this.bad = false});
  final VocIcons? icon;
  final String title;
  final String? sub;
  final Widget? trailing, below;
  final VoidCallback? onTap;
  final bool bad;

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    return InkWell(
      onTap: onTap,
      borderRadius: look.rCard,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 32),
            child: Row(children: [
              if (icon != null) ...[Ic(icon!, size: 20, color: bad ? c.badText : c.dim), const SizedBox(width: 12)],
              Expanded(
                child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text(title, style: TextStyle(color: bad ? c.badText : c.text, fontSize: F.body, height: 1.35)),
                  if (sub != null) Padding(padding: const EdgeInsets.only(top: 2), child: Text(sub!, style: TextStyle(color: c.faint, fontSize: F.small, height: 1.35))),
                ]),
              ),
              if (trailing != null) ...[const SizedBox(width: 12), trailing!],
            ]),
          ),
          if (below != null) Padding(padding: const EdgeInsets.only(top: 8, bottom: 2), child: below),
        ]),
      ),
    );
  }
}

/// 开关的一行：点整行都能切
class SwitchRow extends StatelessWidget {
  const SwitchRow({super.key, required this.title, this.sub, required this.value, required this.onChanged});
  final String title;
  final String? sub;
  final bool value;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) => MergeSemantics(
        child: SetRow(title: title, sub: sub, onTap: () => onChanged(!value), trailing: Switch(value: value, onChanged: onChanged)),
      );
}

/// 分段按钮：几选一
class Seg<T> extends StatelessWidget {
  const Seg({super.key, required this.options, required this.value, required this.onChanged});
  final List<(T, String)> options;
  final T value;
  final ValueChanged<T> onChanged;

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    final r = Radius.circular(math.max(look.theme.rCtl - 2, 2));
    return Container(
      padding: const EdgeInsets.all(3),
      decoration: BoxDecoration(color: c.raised, borderRadius: look.rCtl),
      child: Row(children: [
        for (final (v, label) in options)
          Expanded(
            child: Semantics(
              button: true,
              selected: v == value,
              inMutuallyExclusiveGroup: true,
              child: Material(
                color: v == value ? c.segOn : Colors.transparent,
                borderRadius: BorderRadius.all(r),
                child: InkWell(
                  borderRadius: BorderRadius.all(r),
                  onTap: v == value ? null : () => onChanged(v),
                  child: Container(
                    constraints: const BoxConstraints(minHeight: 38),
                    alignment: Alignment.center,
                    padding: const EdgeInsets.symmetric(horizontal: 6),
                    child: FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Text(label, style: TextStyle(color: v == value ? c.text : c.dim, fontSize: F.small, fontWeight: v == value ? FontWeight.w700 : FontWeight.w500)),
                    ),
                  ),
                ),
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
  const VolumeRow({super.key, required this.icon, required this.label, required this.gain, required this.onChanged});
  final VocIcons icon;
  final String label;
  final double gain;
  final void Function(double gain, bool save) onChanged;

  @override
  Widget build(BuildContext context) {
    final c = context.c;
    double snap(double p) => (p - 0.5).abs() < 0.02 ? 1.0 : posToGain(p);
    final percent = ConstrainedBox(
      constraints: const BoxConstraints(minWidth: 42),
      child: Text('${(gain * 100).round()}%', textAlign: TextAlign.end, style: TextStyle(color: c.dim, fontSize: F.small, fontFeatures: const [FontFeature.tabularFigures()])),
    );
    final name = Text(label, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(color: c.text, fontSize: F.body));
    final slider = Slider(
      value: gainToPos(gain).clamp(0.0, 1.0),
      semanticFormatterCallback: (p) => '${(snap(p) * 100).round()}%',
      onChanged: (p) => onChanged(snap(p), false),
      onChangeEnd: (p) => onChanged(snap(p), true),
    );
    return LayoutBuilder(builder: (context, box) {
      final lead = [Ic(icon, size: 20, color: c.dim), const SizedBox(width: 10)];
      if (tight(context, box.maxWidth)) {
        return Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
          Row(children: [...lead, Expanded(child: name), percent]),
          slider,
        ]);
      }
      return Row(children: [...lead, Expanded(flex: 2, child: name), Expanded(flex: 5, child: slider), percent]);
    });
  }
}

/// 麦克风实时电平条（-80～0 dB），竖线 = 超过它就算在说话（第 109 项）
class LevelMeter extends StatelessWidget {
  const LevelMeter({super.key});

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
        // 一直在动，不让读屏软件跟着念；画在自己的图层里，不带着整页重画
        child: RepaintBoundary(
          child: SizedBox(height: 18, width: double.infinity, child: CustomPaint(painter: _LevelPainter(voc.level, context.c))),
        ),
      );
}

class _LevelPainter extends CustomPainter {
  _LevelPainter(this.level, this.c) : super(repaint: level);
  final ValueListenable<(double, double)> level;
  final Pal c;

  @override
  void paint(Canvas canvas, Size size) {
    double pos(double db) => ((db + 80) / 80).clamp(0.0, 1.0);
    final (db, line) = level.value;
    void bar(double w, Color color) {
      if (w <= 0) return;
      canvas.drawRRect(RRect.fromLTRBR(0, size.height / 2 - 4, w, size.height / 2 + 4, const Radius.circular(4)), Paint()..color = color);
    }

    bar(size.width, c.raised);
    bar(size.width * pos(db), db >= line ? c.speak : c.faint);
    canvas.drawRect(Rect.fromLTWH((size.width - 2) * pos(line), 0, 2, size.height), Paint()..color = c.text);
  }

  @override
  bool shouldRepaint(_LevelPainter old) => old.level != level || old.c != c;
}

/// 底下弹出的一句话
void snack(BuildContext context, String text) => ScaffoldMessenger.of(context)
  ..hideCurrentSnackBar()
  ..showSnackBar(SnackBar(content: Text(text)));

/// 几个人的名字：3 个以内直接写，多了先写人数（一行放不下时人数还看得到）
String namesOf(Iterable<Member> list) {
  final names = list.map((u) => u.name).join(t('name_sep'));
  return list.length <= 3 ? names : t('names_many', {'n': list.length, 'names': names});
}

/// 叠在一起的小头像
class AvatarStack extends StatelessWidget {
  const AvatarStack(this.users, {super.key, required this.back, this.max = 3});
  final List<Member> users;
  final Color back;
  final int max;

  @override
  Widget build(BuildContext context) {
    final show = users.take(max).toList();
    if (show.isEmpty) return const SizedBox.shrink();
    const s = 24.0, step = 19.0;
    return SizedBox(
      width: step * (show.length - 1) + s + 4,
      height: s + 4,
      child: Stack(children: [
        for (final (i, u) in show.indexed)
          Positioned(
            left: i * step,
            child: Container(
              padding: const EdgeInsets.all(2),
              decoration: BoxDecoration(color: back, borderRadius: context.look.avaRadius(s + 4)),
              child: Avatar(name: u.name, user: u, size: s, badge: false),
            ),
          ),
      ]),
    );
  }
}
