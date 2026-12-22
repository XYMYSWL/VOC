// 房间页（第 110 项）：上面是共享的画面，中间是频道里的人，下面一排按钮位置永远不变
import 'dart:async';
import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import 'chat.dart';
import 'home.dart';
import 'icons.dart';
import 'look.dart';
import 'main.dart';
import 'native.dart';
import 'person.dart';
import 'strings.dart';
import 'themes.dart';
import 'watch.dart';
import 'widgets.dart';

/// 打开房间页（已经开着就不再开一层）
void openRoom(BuildContext context, int channel) {
  if (_RoomPageState._open > 0) return;
  Navigator.of(context).push(MaterialPageRoute(fullscreenDialog: true, builder: (_) => RoomPage(channel: channel)));
}

class RoomPage extends StatefulWidget {
  const RoomPage({super.key, required this.channel});
  final int channel;

  @override
  State<RoomPage> createState() => _RoomPageState();
}

class _RoomPageState extends State<RoomPage> {
  static int _open = 0;

  /// 已经进到频道里了（刚点「加入」时还要等服务器答复）
  bool _entered = false;
  Timer? _wait;

  @override
  void initState() {
    super.initState();
    _open++;
    _entered = voc.myChannel != null;
    voc.addListener(_changed);
    // 一直没进去（频道刚被删了、人满了）：回到频道列表
    if (!_entered) _wait = Timer(const Duration(seconds: 8), _close);
  }

  @override
  void dispose() {
    _open--;
    _wait?.cancel();
    voc.removeListener(_changed);
    // 离开这一页就不看了，省流量；聊天页盖在上面时还接着看
    Future.microtask(voc.closeWatch);
    super.dispose();
  }

  void _close() {
    if (mounted) Navigator.of(context).popUntil((r) => r.isFirst);
  }

  void _changed() {
    if (voc.myChannel != null) {
      _entered = true;
      _wait?.cancel();
    } else if (_entered) {
      _close();
      return;
    }
    if (mounted) setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final c = context.c;
    final id = voc.myChannel ?? widget.channel;
    final ch = voc.channels.where((x) => x.id == id).firstOrNull;
    final all = voc.inChannel(id);
    // 自己排在最后（第 110-D-32 条）
    final people = [...all.where((u) => u.id != voc.me), ...all.where((u) => u.id == voc.me)];
    final sharers = people.where((u) => u.sharing && u.id != voc.me && u.id != voc.watchPeer).toList();
    final speaker = voc.speakerOn;
    return Frame(
      top: TopBar(
        lead: IcButton(VocIcons.chevronDown, tip: t('minimize'), color: c.sideText, onTap: () => Navigator.of(context).maybePop()),
        title: ch?.name ?? '',
        sub: _entered ? null : t('joining'),
        actions: [
          IcButton(VocIcons.speaker, tip: t(speaker ? 'to_earpiece' : 'to_speaker'), color: speaker ? c.sideText : c.sideFaint, onTap: () {
            voc.setSpeaker(!speaker);
            snack(context, t(speaker ? 'now_earpiece' : 'now_speaker'));
          }),
        ],
      ),
      body: Stack(children: [
        Column(children: [
          const Notices(),
          Expanded(
            child: Stack(fit: StackFit.expand, children: [
              LayoutBuilder(
                builder: (context, box) => SingleChildScrollView(
                  child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                    if (voc.watchPeer != null) ShareView(maxHeight: box.maxHeight * (box.maxWidth > box.maxHeight ? 0.85 : 0.5)),
                    for (final u in sharers)
                      Strip(icon: u.camera ? VocIcons.camera : VocIcons.screen, text: t(u.camera ? 'x_camera' : 'x_sharing', {'x': u.name}), action: t('watch'), onTap: () => voc.openWatch(u.id)),
                    _People(people: people, commander: ch?.commander, width: box.maxWidth),
                  ]),
                ),
              ),
              if (voc.myShare == 'camera' && voc.preview != null) SelfPreviewView(p: voc.preview!),
            ]),
          ),
          if (_entered) const _LastLine(),
        ]),
        // 闭着麦说话（第 110-C-6 条）：贴着下面的麦克风按钮
        if (voc.mutedTalk) const Positioned(left: 10, right: 10, bottom: 10, child: _MutedHint()),
      ]),
      bottom: const RoomBar(),
    );
  }
}

/// 频道里的人：一行 4 个（人少又没在看画面时放大，一行 3 个）
class _People extends StatelessWidget {
  const _People({required this.people, required this.commander, required this.width});
  final List<Member> people;
  final int? commander;
  final double width;

  @override
  Widget build(BuildContext context) {
    final big = people.length <= 6 && voc.watchPeer == null;
    final w = width - 20;
    final scale = MediaQuery.textScalerOf(context).scale(10) / 10;
    final cols = math.max(big || scale > 1.4 ? 3 : 4, (w / ((big ? 140 : 104) * math.max(1, scale))).floor());
    return Padding(
      padding: const EdgeInsets.fromLTRB(10, 20, 10, 16),
      child: Wrap(runSpacing: big ? 22 : 16, children: [for (final u in people) SizedBox(width: w / cols, child: _tile(context, u, big ? 72 : 54))]),
    );
  }

  Widget _tile(BuildContext context, Member u, double size) {
    final look = context.look, c = look.c;
    final me = u.id == voc.me;
    final talking = voc.isSpeaking(u);
    final plate = talking && look.theme.speak == SpeakStyle.plate;
    final changed = !me && u.changed;
    final icons = <(VocIcons, Color)>[
      if (commander == u.id) (VocIcons.megaphone, c.accentText),
      if (u.sharing) (u.camera ? VocIcons.camera : VocIcons.screen, c.accentText),
      if (u.music != null) (VocIcons.music, c.accentText),
      if (u.muted) (VocIcons.micOff, c.bad),
      if (u.deafened) (VocIcons.headphonesOff, c.bad),
      if (changed) (VocIcons.shield, c.bad),
    ];
    final color = plate ? c.on : (look.nameColor(u.color) ?? (talking ? c.text : c.dim));
    final label = [
      u.name,
      if (me) t('me'),
      if (commander == u.id) t('shotcaller'),
      if (talking) t('is_talking', {'x': ''}).trim(),
      if (u.muted) t('is_muted'),
      if (u.deafened) t('is_deafened'),
      if (u.sharing) t(u.camera ? 'camera_on' : 'sharing'),
      if (changed) t('id_changed'),
    ].join(', ');
    return Semantics(
      button: !me,
      label: label,
      excludeSemantics: true,
      child: InkResponse(
        onTap: me ? null : () => showPerson(context, u.id),
        radius: size,
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Avatar(name: u.name, user: u, size: size, speaking: talking),
          SizedBox(height: size > 60 ? 12 : 9),
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
            decoration: plate ? BoxDecoration(color: c.accent, borderRadius: look.rCtl) : null,
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              Flexible(
                child: Text(u.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: color, fontSize: size > 60 ? F.body : F.small, fontWeight: talking ? FontWeight.w700 : FontWeight.w500, height: 1.35)),
              ),
              for (final (i, col) in icons) Padding(padding: const EdgeInsets.only(left: 3), child: Ic(i, size: 15, color: plate ? c.on : col)),
            ]),
          ),
        ]),
      ),
    );
  }
}

/// 最后一句频道聊天 + 打开聊天
class _LastLine extends VocView {
  const _LastLine();

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    final last = voc.room.where((l) => !l.system).lastOrNull;
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 0, 12, 10),
      child: DecoratedBox(
        decoration: look.card(fill: c.raised, radius: look.rCtl),
        child: Material(
          type: MaterialType.transparency,
          child: InkWell(
            borderRadius: look.rCtl,
            onTap: () => openChat(context, const Place.room()),
            child: Container(
              constraints: const BoxConstraints(minHeight: 46),
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
              child: Row(children: [
                Ic(VocIcons.chat, size: 20, color: c.dim),
                const SizedBox(width: 10),
                Expanded(
                  child: last == null
                      ? Text(t('nobody_wrote'), maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: c.faint, fontSize: F.small))
                      : Text.rich(
                          TextSpan(children: [
                            TextSpan(text: '${last.from}  ', style: TextStyle(fontWeight: FontWeight.w700, color: c.text)),
                            TextSpan(text: MessagesTab.preview(last, names: false)),
                          ]),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(color: c.dim, fontSize: F.small),
                        ),
                ),
                const SizedBox(width: 10),
                if (voc.unreadRoom > 0) Padding(padding: const EdgeInsets.only(right: 8), child: Count(voc.unreadRoom)),
                if (tight(context, MediaQuery.sizeOf(context).width))
                  Ic(VocIcons.chevronRight, size: 20, color: c.accentText)
                else
                  Text(t('open_chat'), style: TextStyle(color: c.accentText, fontSize: F.small, fontWeight: FontWeight.w700)),
              ]),
            ),
          ),
        ),
      ),
    );
  }
}

class _MutedHint extends StatelessWidget {
  const _MutedHint();

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    return Semantics(
      liveRegion: true,
      child: Material(
        color: c.badFill,
        borderRadius: look.rCard,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 8, 8, 8),
          child: Row(children: [
            const Ic(VocIcons.micOff, size: 20, color: Colors.white),
            const SizedBox(width: 10),
            Expanded(child: Text(t('muted_hint'), style: const TextStyle(color: Colors.white, fontSize: F.small, fontWeight: FontWeight.w600, height: 1.35))),
            const SizedBox(width: 8),
            FilledButton(
              style: FilledButton.styleFrom(backgroundColor: Colors.white, foregroundColor: c.badFill, minimumSize: const Size(44, 40), padding: const EdgeInsets.symmetric(horizontal: 14), textStyle: context.btn(F.small, FontWeight.w700)),
              onPressed: () => voc.cmd('mute', {'on': false}),
              child: Text(t('unmute')),
            ),
          ]),
        ),
      ),
    );
  }
}

/// 底下一排：麦克风、耳机、共享屏幕、摄像头、离开；按键说话时上面多一条「按住说话」
class RoomBar extends VocView {
  const RoomBar({super.key});

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    Widget button(VocIcons icon, String tip, VoidCallback onTap, {Color? back, Color? color, bool solid = false}) => Expanded(
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 4),
            child: Tooltip(
              message: tip,
              child: Material(
                color: back ?? c.raised,
                borderRadius: look.rBtn,
                child: InkWell(borderRadius: look.rBtn, onTap: onTap, child: SizedBox(height: 50, child: Center(child: Ic(icon, size: 24, color: color ?? c.text, solid: solid)))),
              ),
            ),
          ),
        );
    final screen = voc.myShare == 'screen', camera = voc.myShare == 'camera';
    return Container(
      decoration: BoxDecoration(color: c.panel, border: Border(top: BorderSide(color: c.line))),
      child: SafeArea(
        top: false,
        child: Center(
          heightFactor: 1,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 560),
            child: Padding(
              padding: const EdgeInsets.fromLTRB(10, 10, 10, 10),
              child: Column(mainAxisSize: MainAxisSize.min, children: [
                if (voc.ptt) const Padding(padding: EdgeInsets.fromLTRB(4, 0, 4, 10), child: HoldToTalk()),
                Row(children: [
                  button(voc.muted ? VocIcons.micOff : VocIcons.mic, t(voc.muted ? 'unmute' : 'mute'), () => voc.cmd('mute', {'on': !voc.muted}), back: voc.muted ? c.badSoft : null, color: voc.muted ? c.badText : null),
                  button(voc.deafened ? VocIcons.headphonesOff : VocIcons.headphones, t(voc.deafened ? 'undeafen' : 'deafen'), () => voc.cmd('deafen', {'on': !voc.deafened}),
                      back: voc.deafened ? c.badSoft : null, color: voc.deafened ? c.badText : null),
                  if (voc.canShareScreen) button(VocIcons.screen, t(screen ? 'stop_share' : 'share_screen'), () => toggleShare(context, null), back: screen ? c.accent : null, color: screen ? c.on : null),
                  if (voc.canVideo) button(VocIcons.camera, t(camera ? 'stop_camera' : 'camera'), () => toggleShare(context, true), back: camera ? c.accent : null, color: camera ? c.on : null),
                  button(VocIcons.leave, t('leave'), () => voc.cmd('leave'), back: c.badFill, color: Colors.white, solid: true),
                ]),
              ]),
            ),
          ),
        ),
      ),
    );
  }
}

/// 按住说话：按下就发，松开、划走、页面关掉都会停
class HoldToTalk extends StatefulWidget {
  const HoldToTalk({super.key, this.compact = false});
  final bool compact;

  @override
  State<HoldToTalk> createState() => _HoldToTalkState();
}

class _HoldToTalkState extends State<HoldToTalk> {
  bool _down = false;

  void _changed() => setState(() {});

  @override
  void initState() {
    super.initState();
    voc.addListener(_changed);
  }

  void _set(bool down) {
    if (_down == down) return;
    _down = down;
    voc.cmd('ptt', {'down': down});
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    voc.removeListener(_changed);
    if (_down) {
      _down = false;
      Future.microtask(() => voc.cmd('ptt', {'down': false}));
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    final fg = _down ? c.on : c.accentText;
    final text = Text(t(_down && voc.meTalking && !widget.compact ? 'you_talking' : 'hold_to_talk'), maxLines: 1, style: TextStyle(color: fg, fontSize: widget.compact ? F.small : F.body, fontWeight: FontWeight.w700));
    return Semantics(
      button: true,
      child: Listener(
        onPointerDown: (_) => _set(true),
        onPointerUp: (_) => _set(false),
        onPointerCancel: (_) => _set(false),
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 90),
          height: widget.compact ? 44 : 54,
          constraints: BoxConstraints(maxWidth: widget.compact ? 130 : double.infinity),
          padding: EdgeInsets.symmetric(horizontal: widget.compact ? 14 : 18),
          alignment: Alignment.center,
          decoration: BoxDecoration(color: _down ? c.accent : (widget.compact ? c.raised : c.soft), borderRadius: widget.compact ? BorderRadius.circular(22) : look.rBtn),
          child: FittedBox(
            fit: BoxFit.scaleDown,
            child: Row(mainAxisSize: MainAxisSize.min, children: [if (!widget.compact) ...[Ic(VocIcons.mic, size: 22, color: fg), const SizedBox(width: 8)], text]),
          ),
        ),
      ),
    );
  }
}

/// 共享屏幕（front == null）/ 摄像头：在共享同一种就停，否则（换一种也行）开始
Future<void> toggleShare(BuildContext context, bool? front) async {
  final kind = front == null ? 'screen' : 'camera';
  if (voc.myShare == kind) {
    await voc.shareStop();
    return;
  }
  if (voc.myShare != null) await voc.shareStop();
  final e = await voc.share(cameraFront: front);
  if (e != null && e.isNotEmpty && context.mounted) snack(context, t('share_failed', {'e': e}));
}
