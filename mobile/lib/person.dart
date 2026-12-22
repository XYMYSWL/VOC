// 名片（第 110-C-5 条）：点谁弹出谁，音量放最上面；线路、核对安全码也在这里
import 'package:material_ui/material_ui.dart' hide Route;

import 'chat.dart';
import 'icons.dart';
import 'look.dart';
import 'main.dart';
import 'native.dart';
import 'strings.dart';
import 'widgets.dart';

/// 状态、在做什么：列表里名字下面的一句
String? doingOf(Member u) {
  if (u.id != voc.me && u.changed) return t('id_changed');
  if (u.sharing) return t(u.camera ? 'camera_on' : 'sharing');
  if (u.music != null) return t('music', {'x': u.music!});
  if (u.statusText != null && u.statusText!.isNotEmpty) return u.statusText;
  return switch (u.status) { 1 => t('st_away'), 2 => t('st_dnd'), _ => null };
}

/// 名字 + 称号
class NameLine extends StatelessWidget {
  const NameLine(this.u, {super.key, this.size = F.body});
  final Member u;
  final double size;

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    return Text.rich(
      TextSpan(children: [
        TextSpan(text: u.name, style: TextStyle(color: look.nameColor(u.color) ?? c.text, fontWeight: FontWeight.w600)),
        if (u.id == voc.me) TextSpan(text: ' ${t('me')}', style: TextStyle(color: c.faint, fontSize: F.small)),
        if (u.title != null && u.title!.isNotEmpty) TextSpan(text: '  ${u.title}', style: TextStyle(color: c.dim, fontSize: F.small)),
      ]),
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(fontSize: size, height: 1.35),
    );
  }
}

/// 列表里的一个人
class PersonRow extends StatelessWidget {
  const PersonRow(this.u, {super.key, this.onTap});
  final Member u;

  /// 不给就弹出名片
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final c = context.c;
    final me = u.id == voc.me;
    final changed = !me && u.changed;
    final ch = voc.channels.where((x) => x.id == u.channel).firstOrNull;
    // 从「消息」里点进来时顺便写他在哪个频道
    final sub = doingOf(u) ?? (onTap != null && ch != null ? t('in_channel', {'x': ch.name}) : null);
    return InkWell(
      onTap: me ? null : (onTap ?? () => showPerson(context, u.id)),
      onLongPress: me ? null : () => showPerson(context, u.id),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 56),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 7),
          child: Row(children: [
            Avatar(name: u.name, user: u, size: 38, speaking: voc.isSpeaking(u)),
            const SizedBox(width: 14),
            Expanded(
              child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
                NameLine(u),
                if (sub != null) Text(sub, maxLines: changed ? 2 : 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: changed ? c.badText : c.faint, fontSize: F.small, height: 1.35)),
              ]),
            ),
            if (changed) const Padding(padding: EdgeInsets.only(left: 8), child: _Mark(VocIcons.shield, 'verify_title')),
            if (u.muted) const Padding(padding: EdgeInsets.only(left: 8), child: _Mark(VocIcons.micOff, 'is_muted')),
            if (u.deafened) const Padding(padding: EdgeInsets.only(left: 8), child: _Mark(VocIcons.headphonesOff, 'is_deafened')),
          ]),
        ),
      ),
    );
  }
}

class _Mark extends StatelessWidget {
  const _Mark(this.icon, this.label);
  final VocIcons icon;
  final String label;

  @override
  Widget build(BuildContext context) => Semantics(label: t(label), child: Ic(icon, size: 19, color: context.c.bad));
}

void showPerson(BuildContext context, int id) {
  if (id == voc.me || voc.user(id) == null) return;
  showModalBottomSheet(
    context: context,
    showDragHandle: true,
    isScrollControlled: true,
    constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.88, maxWidth: 640),
    builder: (_) => _Person(id: id),
  );
}

class _Person extends StatefulWidget {
  const _Person({required this.id});
  final int id;

  @override
  State<_Person> createState() => _PersonState();
}

class _PersonState extends State<_Person> {
  late Member _u = voc.user(widget.id)!;
  late final List<double> _vol = [..._u.volumes];
  bool _routes = false;

  void _volume(int i, String kind, double v, bool save) {
    final e = voc.cmd('volume', {'user': widget.id, 'vol': v, 'kind': kind, 'save': save});
    if (e != null && save) snack(context, e);
    setState(() => _vol[i] = v);
  }

  void _apply(Route r, {String? voice, String? video, bool? hide}) {
    final e = voc.cmd('set_route', {'user': widget.id, 'voice': voice ?? r.voice, 'video': video ?? r.video, 'hide_ip': hide ?? r.hideIp});
    if (e != null) snack(context, e);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: voc,
        builder: (context, _) {
          final c = context.c;
          final now = voc.user(widget.id);
          final here = now != null;
          final u = _u = now ?? _u;
          final r = u.route;
          final route = r == null
              ? null
              : switch (r.now) {
                  'direct' => t('route_now_direct', {'ms': r.ms}),
                  'via' => t('route_now_via', {'x': r.via ?? '?', 'ms': r.ms}),
                  'punching' => t('route_now_punching'),
                  _ => t('route_now_server'),
                };
          final watchable = here && u.sharing && voc.myChannel != null && u.channel == voc.myChannel && voc.canVideo && voc.watchPeer != u.id;
          final small = TextStyle(color: c.dim, fontSize: F.small, height: 1.4);
          final seg = [('auto', t('route_auto')), ('direct', t('route_direct')), ('server', t('route_server'))];
          return SafeArea(
            child: SingleChildScrollView(
              padding: const EdgeInsets.fromLTRB(18, 0, 18, 18),
              child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                Row(children: [
                  Avatar(name: u.name, user: u, size: 58, back: c.panel, speaking: here && voc.isSpeaking(u)),
                  const SizedBox(width: 16),
                  Expanded(
                    child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                      NameLine(u, size: F.h2),
                      Text(here ? (doingOf(u) ?? t('st_online')) : t('st_offline'), maxLines: 2, overflow: TextOverflow.ellipsis, style: small.copyWith(color: here && u.changed ? c.badText : c.dim)),
                      if (route != null) Text(route, style: small.copyWith(color: c.faint)),
                    ]),
                  ),
                ]),
                if (here && u.changed) Strip(icon: VocIcons.shield, kind: StripKind.bad, text: t('id_changed'), action: t('verify'), onTap: () => verifyPerson(context, u), margin: const EdgeInsets.only(top: 14)),
                const SizedBox(height: 14),
                VolumeRow(icon: VocIcons.speaker, label: t('volume_voice'), gain: _vol[0], onChanged: (v, s) => _volume(0, 'voice', v, s)),
                if (u.sharing && !u.camera) VolumeRow(icon: VocIcons.screen, label: t('volume_share'), gain: _vol[1], onChanged: (v, s) => _volume(1, 'share', v, s)),
                if (u.music != null) VolumeRow(icon: VocIcons.music, label: t('volume_music'), gain: _vol[2], onChanged: (v, s) => _volume(2, 'music', v, s)),
                Text(t('volume_help'), style: small.copyWith(color: c.faint)),
                const SizedBox(height: 16),
                ButtonsRow(children: [
                  FilledButton.icon(
                    onPressed: () {
                      Navigator.pop(context);
                      openChat(navKey.currentContext!, Place.dm(u.id, u.name));
                    },
                    icon: Ic(VocIcons.chat, size: 20, color: c.on),
                    label: FitText(t('send_dm')),
                  ),
                  if (watchable)
                    FilledButton.icon(
                      style: FilledButton.styleFrom(backgroundColor: c.soft, foregroundColor: c.accentText),
                      onPressed: () {
                        Navigator.pop(context);
                        voc.openWatch(u.id);
                      },
                      icon: Ic(VocIcons.eye, size: 20, color: c.accentText),
                      label: FitText(t('watch')),
                    ),
                ]),
                // 和他的线路（第 104 项）：平时用不到，收着
                if (r != null) ...[
                  const SizedBox(height: 8),
                  Semantics(
                    button: true,
                    expanded: _routes,
                    child: InkWell(
                      borderRadius: context.look.rCtl,
                      onTap: () => setState(() => _routes = !_routes),
                      child: ConstrainedBox(
                        constraints: const BoxConstraints(minHeight: 48),
                        child: Row(children: [
                          Ic(VocIcons.wifi, size: 20, color: c.dim),
                          const SizedBox(width: 10),
                          Expanded(child: Text(t('route_title'), style: TextStyle(color: c.text, fontSize: F.body))),
                          Ic(_routes ? VocIcons.chevronUp : VocIcons.chevronDown, size: 20, color: c.dim),
                        ]),
                      ),
                    ),
                  ),
                  if (_routes) ...[
                    Text(t('voice_route'), style: small),
                    const SizedBox(height: 6),
                    Seg(options: seg, value: r.voice, onChanged: (v) => _apply(r, voice: v)),
                    const SizedBox(height: 14),
                    Text(t('video_route'), style: small),
                    const SizedBox(height: 6),
                    Seg(options: seg, value: r.video, onChanged: (v) => _apply(r, video: v)),
                    const SizedBox(height: 8),
                    MergeSemantics(
                      child: InkWell(
                        onTap: () => _apply(r, hide: !r.hideIp),
                        child: Padding(
                          padding: const EdgeInsets.symmetric(vertical: 6),
                          child: Row(children: [
                            Expanded(
                              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                                Text(t('hide_ip'), style: TextStyle(color: c.text, fontSize: F.body)),
                                Text(t('hide_ip_desc'), style: small.copyWith(color: c.faint)),
                              ]),
                            ),
                            const SizedBox(width: 12),
                            Switch(value: r.hideIp, onChanged: (v) => _apply(r, hide: v)),
                          ]),
                        ),
                      ),
                    ),
                    const SizedBox(height: 6),
                    Text(t('route_help'), style: small.copyWith(color: c.faint)),
                  ],
                ],
              ]),
            ),
          );
        },
      );
}

/// 核对安全码（第 103 项）：对方的、我的，一致就信任
Future<void> verifyPerson(BuildContext context, Member u) async {
  final ok = await showDialog<bool>(
    context: context,
    builder: (context) {
      final look = context.look, c = look.c;
      Widget code(String label, String value) => Padding(
            padding: const EdgeInsets.only(top: 12),
            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              Text(label, style: TextStyle(color: c.dim, fontSize: F.small)),
              const SizedBox(height: 4),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
                decoration: BoxDecoration(color: c.raised, borderRadius: look.rCtl),
                child: SafetyCode(value),
              ),
            ]),
          );
      return AlertDialog(
        title: Text(t('verify_title')),
        content: SizedBox(
          width: 420,
          child: SingleChildScrollView(
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              Text(t('verify_body', {'x': u.name})),
              const SizedBox(height: 8),
              Text(t('verify_how', {'x': u.name}), style: TextStyle(color: c.dim, fontSize: F.small, height: 1.4)),
              code(t('their_code', {'x': u.name}), u.safety ?? ''),
              code(t('my_code'), voc.mySafety),
              const SizedBox(height: 12),
              Text(t('verify_where', {'x': u.name}), style: TextStyle(color: c.faint, fontSize: F.small, height: 1.4)),
            ]),
          ),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: Text(t('later'))),
          FilledButton(onPressed: () => Navigator.pop(context, true), child: Text(t('trust_ok'))),
        ],
      );
    },
  );
  if (ok != true) return;
  final e = voc.cmd('trust', {'user': u.id});
  if (e != null && context.mounted) snack(context, e);
}

/// 安全码：等宽数字，能选中复制
class SafetyCode extends StatelessWidget {
  const SafetyCode(this.value, {super.key});
  final String value;

  @override
  Widget build(BuildContext context) {
    // 六组数字排成两行、每行三组，念的时候不容易串行；字很大时整块缩小，不折行
    final g = value.split(' ');
    final text = g.length == 6 ? '${g.take(3).join('  ')}\n${g.skip(3).join('  ')}' : value;
    return FittedBox(
      fit: BoxFit.scaleDown,
      alignment: Alignment.centerLeft,
      child: SelectableText(text, style: TextStyle(color: context.c.text, fontSize: F.h2, letterSpacing: 0.8, height: 1.5, fontFeatures: const [FontFeature.tabularFigures()])),
    );
  }
}
