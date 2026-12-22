// 「我」（第 110 项）：自己是谁 + 全部设置，按用途分组
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'icons.dart';
import 'look.dart';
import 'main.dart';
import 'person.dart';
import 'strings.dart';
import 'themes.dart';
import 'widgets.dart';

class MeTab extends StatefulWidget {
  const MeTab({super.key});

  @override
  State<MeTab> createState() => _MeTabState();
}

class _MeTabState extends State<MeTab> {
  double? _dragDb; // 正在拖的阈值

  void _cmd(String op, Map<String, dynamic> args) {
    final e = voc.cmd(op, args);
    if (e != null) snack(context, e);
  }

  void _sens({bool? auto, double? db, bool save = true}) {
    final e = voc.cmd('sensitivity', {'auto': auto ?? voc.vadAuto, 'db': ?db, 'save': save});
    if (e != null && save) snack(context, e);
    setState(() => _dragDb = save ? null : db);
  }

  Future<void> _forget() async {
    final ok = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(t('forget_code')),
        content: Text(t('forget_ask')),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: Text(t('cancel'))),
          FilledButton(onPressed: () => Navigator.pop(context, true), child: Text(t('forget_do'))),
        ],
      ),
    );
    if (ok != true || !mounted) return;
    final e = voc.cmd('forget_code');
    snack(context, e ?? t('forgot'));
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: voc,
        builder: (context, _) {
          final c = context.c;
          final me = voc.myself;
          final note = TextStyle(color: c.faint, fontSize: F.small, height: 1.4);
          final db = (_dragDb ?? voc.vadDb).clamp(-80.0, -10.0);
          return ListView(padding: const EdgeInsets.only(top: 6, bottom: 24), children: [
            if (me != null)
              Padding(
                padding: const EdgeInsets.fromLTRB(18, 12, 18, 2),
                child: Row(children: [
                  Avatar(name: me.name, user: me, size: 58),
                  const SizedBox(width: 16),
                  Expanded(
                    child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                      Text(me.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: c.text, fontSize: F.h1, fontWeight: FontWeight.w700, height: 1.3)),
                      Text(voc.serverName, maxLines: 1, overflow: TextOverflow.ellipsis, style: note),
                    ]),
                  ),
                ]),
              ),
            Section(title: t('appearance'), children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(14, 12, 14, 14),
                child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                  Text(t('theme'), style: TextStyle(color: c.text, fontSize: F.body)),
                  const SizedBox(height: 10),
                  const ThemePicker(),
                  const SizedBox(height: 14),
                  Seg(options: [(0, t('follow_system')), (1, t('light')), (2, t('dark'))], value: voc.mode, onChanged: (m) => _cmd('theme', {'id': voc.theme, 'mode': m})),
                ]),
              ),
              SetRow(
                title: t('language'),
                below: Seg(
                  options: const [(Lang.zh, '中文'), (Lang.en, 'English'), (Lang.ja, '日本語')],
                  value: lang,
                  onChanged: (l) {
                    lang = l;
                    _cmd('lang', {'code': langCode(l)});
                    setState(() {});
                  },
                ),
              ),
            ]),
            Section(title: t('talking'), children: [
              SetRow(
                title: t('input_mode'),
                sub: t(voc.ptt ? 'push_to_talk_desc' : 'voice_activity_desc'),
                below: Seg(options: [(false, t('voice_activity')), (true, t('push_to_talk'))], value: voc.ptt, onChanged: (v) => _cmd('ptt_mode', {'on': v})),
              ),
              // 灵敏度（第 109 项）：按键说话时用不到
              if (!voc.ptt)
                SetRow(
                  title: t('sensitivity'),
                  sub: t(voc.vadAuto ? 'sens_auto_desc' : 'sens_manual_desc'),
                  below: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                    Seg(options: [(true, t('sens_auto')), (false, t('sens_manual'))], value: voc.vadAuto, onChanged: (v) => _sens(auto: v)),
                    const SizedBox(height: 12),
                    if (voc.myChannel == null) Text(t('level_need_voice'), style: note) else const LevelMeter(),
                    if (!voc.vadAuto)
                      Row(children: [
                        Expanded(
                          child: Slider(
                            min: -80,
                            max: -10,
                            value: db,
                            semanticFormatterCallback: (v) => '${v.round()} dB',
                            onChanged: (v) => _sens(db: v.roundToDouble(), save: false),
                            onChangeEnd: (v) => _sens(db: v.roundToDouble()),
                          ),
                        ),
                        Text('${db.round()} dB', style: TextStyle(color: c.dim, fontSize: F.small, fontFeatures: const [FontFeature.tabularFigures()])),
                      ]),
                  ]),
                ),
              SwitchRow(title: t('denoise'), sub: t('denoise_desc'), value: voc.denoise, onChanged: (v) => _cmd('denoise', {'on': v})),
              SwitchRow(title: t('speaker'), sub: t('speaker_desc'), value: voc.speakerOn, onChanged: voc.setSpeaker),
            ]),
            Section(title: t('network'), children: [
              SwitchRow(title: t('p2p'), sub: t('p2p_desc'), value: voc.p2p, onChanged: (v) => _cmd('set_p2p', {'on': v})),
              SwitchRow(title: t('relay'), sub: t('relay_desc'), value: voc.relay, onChanged: (v) => _cmd('set_relay', {'on': v})),
              SwitchRow(title: t('share_p2p_only'), sub: t('share_p2p_only_desc'), value: voc.shareP2pOnly, onChanged: (v) => _cmd('set_share_p2p_only', {'on': v})),
            ]),
            Section(title: t('encryption'), children: [
              SetRow(icon: VocIcons.shield, title: t('my_code'), sub: t('my_code_desc'), below: SafetyCode(voc.mySafety)),
            ]),
            Section(title: t('help'), children: [
              SetRow(
                icon: VocIcons.copy,
                title: t('copy_log'),
                sub: t('copy_log_desc'),
                onTap: () {
                  Clipboard.setData(ClipboardData(text: voc.readLog()));
                  snack(context, t('copied'));
                },
              ),
              SetRow(icon: VocIcons.info, title: 'VOC ${voc.version}', sub: t('e2e')),
            ]),
            Section(title: t('account'), children: [
              if (voc.hasCode) SetRow(icon: VocIcons.key, title: t('forget_code'), onTap: _forget),
              SetRow(
                icon: VocIcons.logout,
                title: t('sign_out'),
                bad: true,
                onTap: () {
                  voc.clearMedia();
                  voc.cmd('logout');
                },
              ),
            ]),
          ]);
        },
      );
}

/// 8 套主题的小样：顶栏、内容、强调色、说话色都是它自己的
class ThemePicker extends VocView {
  const ThemePicker({super.key});

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    return LayoutBuilder(builder: (context, box) {
      final cols = box.maxWidth > 560 ? 8 : 4;
      const gap = 10.0;
      final w = (box.maxWidth - gap * (cols - 1)) / cols;
      return Wrap(spacing: gap, runSpacing: 12, children: [
        for (final (i, th) in vocThemes.indexed)
          SizedBox(
            width: w,
            child: Semantics(
              button: true,
              selected: i == voc.theme,
              inMutuallyExclusiveGroup: true,
              label: th.name[lang.index],
              excludeSemantics: true,
              child: InkWell(
                borderRadius: BorderRadius.circular(10),
                onTap: () => voc.cmd('theme', {'id': i, 'mode': voc.mode}),
                child: Column(children: [
                  Container(
                    height: w * 0.86,
                    padding: const EdgeInsets.all(3),
                    decoration: BoxDecoration(borderRadius: BorderRadius.circular(12), border: Border.all(color: i == voc.theme ? c.accentText : c.line, width: i == voc.theme ? 2 : 1)),
                    child: ClipRRect(borderRadius: BorderRadius.circular(8), child: CustomPaint(size: Size.infinite, painter: _Swatch(th, c.dark ? th.dark : th.light))),
                  ),
                  const SizedBox(height: 5),
                  FittedBox(
                    fit: BoxFit.scaleDown,
                    child: Text(th.name[lang.index], style: TextStyle(color: i == voc.theme ? c.accentText : c.dim, fontSize: F.tab, fontWeight: i == voc.theme ? FontWeight.w700 : FontWeight.w500)),
                  ),
                ]),
              ),
            ),
          ),
      ]);
    });
  }
}

class _Swatch extends CustomPainter {
  _Swatch(this.th, this.c);
  final VocTheme th;
  final Pal c;

  @override
  void paint(Canvas canvas, Size s) {
    Paint p(Color x) => Paint()..color = x;
    final w = s.width, h = s.height;
    canvas.drawRect(Offset.zero & s, p(th.float ? c.page : c.bg));
    final top = h * 0.24, gap = th.float ? 2.0 : 0.0;
    canvas.drawRect(Rect.fromLTWH(0, 0, w, top), p(c.side));
    canvas.drawRect(Rect.fromLTWH(0, top + gap, w, h - top - gap), p(c.bg));
    void bar(double x, double y, double bw, double bh, Color col, [double? r]) => canvas.drawRRect(RRect.fromRectAndRadius(Rect.fromLTWH(x * w, y * h, bw * w, bh * h), Radius.circular(r ?? bh * h / 2)), p(col));
    bar(0.09, 0.09, 0.4, 0.07, c.sideText);
    // 两个头像，前一个在说话
    final a = w * 0.24;
    for (final (i, x) in [0.12, 0.46].indexed) {
      final rect = Rect.fromLTWH(x * w, 0.36 * h, a, a);
      final r = th.avaPx > 0 ? 2.0 : a * th.avaRadius;
      if (i == 0) canvas.drawRRect(RRect.fromRectAndRadius(rect.inflate(3), Radius.circular(r + 3)), p(c.speak));
      if (i == 0) canvas.drawRRect(RRect.fromRectAndRadius(rect.inflate(1.5), Radius.circular(r + 1.5)), p(c.bg));
      canvas.drawRRect(RRect.fromRectAndRadius(rect, Radius.circular(r)), p(c.ava[i == 0 ? 0 : 3]));
    }
    bar(0.09, 0.78, 0.5, 0.13, c.raised, th.rCtl / 3);
    bar(0.66, 0.78, 0.25, 0.13, c.accent, th.rCtl / 3);
  }

  @override
  bool shouldRepaint(_Swatch o) => o.th != th || o.c != c;
}
