// 登录后的主界面（第 110 项）：底部「频道 / 消息 / 我」，正在进行的语音一直留在标签上面
import 'dart:async';
import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import 'chat.dart';
import 'icons.dart';
import 'look.dart';
import 'main.dart';
import 'me.dart';
import 'native.dart';
import 'person.dart';
import 'room.dart';
import 'strings.dart';
import 'widgets.dart';

class HomePage extends StatefulWidget {
  const HomePage({super.key});

  @override
  State<HomePage> createState() => _HomePageState();
}

class _HomePageState extends State<HomePage> with WidgetsBindingObserver {
  int _tab = 0;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  // 回到前台时麦克风还没开起来：再试一次（第 101 项）
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed && voc.audioError != null) voc.retryAudio();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: voc,
        builder: (context, _) => PopScope(
          // 安卓的返回键：先回到「频道」，再退出
          canPop: _tab == 0,
          onPopInvokedWithResult: (did, _) {
            if (!did) setState(() => _tab = 0);
          },
          child: Frame(
            top: switch (_tab) {
              0 => TopBar(title: voc.serverName.isEmpty ? 'VOC' : voc.serverName, lead: const VocLogo(size: 32)),
              1 => TopBar(title: t('messages')),
              _ => TopBar(title: t('me_tab')),
            },
            body: Column(children: [
              const Notices(),
              Expanded(
                child: Stack(fit: StackFit.expand, children: [
                  IndexedStack(index: _tab, children: const [ChannelsTab(), MessagesTab(), MeTab()]),
                  if (voc.myShare == 'camera' && voc.preview != null) SelfPreviewView(p: voc.preview!),
                ]),
              ),
            ]),
            bottom: Column(mainAxisSize: MainAxisSize.min, children: [
              if (voc.myChannel != null) const VoiceCard(),
              _Tabs(tab: _tab, onTab: (i) => setState(() => _tab = i)),
            ]),
          ),
        ),
      );
}

/// 页面顶上的提示：断线重连、麦克风打不开、设置没存上
class Notices extends VocView {
  const Notices({super.key});

  @override
  Widget build(BuildContext context) => Column(mainAxisSize: MainAxisSize.min, children: [
        if (voc.lost)
          Semantics(liveRegion: true, child: Strip(icon: VocIcons.wifi, kind: StripKind.warn, busy: true, text: [t('reconnecting'), voc.reconnectReason].where((s) => s.isNotEmpty).join('\n'))),
        if (voc.shareDropped != null && !voc.lost)
          Strip(
            icon: voc.shareDropped == 'camera' ? VocIcons.camera : VocIcons.screen,
            kind: StripKind.warn,
            text: t('share_dropped'),
            action: t('share_again'),
            onTap: () => toggleShare(context, voc.shareDropped == 'camera' ? voc.cameraFront : null),
            onClose: voc.dismissShareDropped,
          ),
        if (voc.audioError != null) Strip(icon: VocIcons.micOff, kind: StripKind.bad, text: voc.audioError!, action: t('retry'), onTap: voc.retryAudio),
        if (voc.saveError != null) Strip(icon: VocIcons.warn, kind: StripKind.bad, text: voc.saveError!),
      ]);
}

class _Tabs extends StatelessWidget {
  const _Tabs({required this.tab, required this.onTab});
  final int tab;
  final ValueChanged<int> onTab;

  @override
  Widget build(BuildContext context) {
    final c = context.c;
    // 横着拿手机时高度很紧：图标和字排成一行
    final low = MediaQuery.sizeOf(context).height < 480;
    Widget item(int i, VocIcons icon, String label, int unread) {
      final on = i == tab;
      final color = on ? c.accentText : c.faint;
      return Expanded(
        child: Semantics(
          button: true,
          selected: on,
          label: unread > 0 ? '$label, $unread' : label,
          excludeSemantics: true,
          child: InkResponse(
            onTap: () => onTab(i),
            radius: 56,
            child: Padding(
              padding: EdgeInsets.symmetric(vertical: low ? 10 : 8, horizontal: 6),
              child: Flex(direction: low ? Axis.horizontal : Axis.vertical, mainAxisSize: low ? MainAxisSize.max : MainAxisSize.min, mainAxisAlignment: MainAxisAlignment.center, children: [
                Stack(clipBehavior: Clip.none, children: [
                  Ic(icon, size: 24, color: color),
                  if (unread > 0) Positioned(left: 15, top: -5, child: Count(unread)),
                ]),
                SizedBox(width: low ? 12 : 0, height: low ? 0 : 3),
                Flexible(flex: low ? 1 : 0, child: FitText(label, style: TextStyle(color: color, fontSize: F.tab, fontWeight: on ? FontWeight.w700 : FontWeight.w500, height: 1.25))),
              ]),
            ),
          ),
        ),
      );
    }

    return Container(
      decoration: BoxDecoration(color: c.panel, border: Border(top: BorderSide(color: c.line))),
      child: SafeArea(
        top: false,
        child: Material(
          type: MaterialType.transparency,
          child: Row(children: [
            item(0, VocIcons.speaker, t('channels'), 0),
            item(1, VocIcons.chat, t('messages'), voc.unread),
            item(2, VocIcons.user, t('me_tab'), 0),
          ]),
        ),
      ),
    );
  }
}

/// 正在进行的语音：点一下回到房间；闭麦、离开随手就能按
class VoiceCard extends VocView {
  const VoiceCard({super.key});

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    final room = voc.myRoom;
    final people = voc.inChannel(voc.myChannel);
    final talking = people.where((u) => u.id != voc.me && voc.isSpeaking(u)).toList();
    final hint = voc.mutedTalk;
    final sub = voc.lost
        ? t('reconnecting_short')
        : hint
            ? t('muted_hint')
            : talking.isNotEmpty
                ? t('is_talking', {'x': talking.map((u) => u.name).join(t('name_sep'))})
                : voc.meTalking
                    ? t('you_talking')
                    : people.length <= 1
                        ? t('only_you')
                        : t('you_here', {'n': people.length});
    return ColoredBox(
      color: look.theme.float ? c.page : c.bg,
      child: Padding(
        padding: EdgeInsets.fromLTRB(10, look.theme.float ? 0 : 8, 10, 8),
        child: Material(
          color: c.soft,
          borderRadius: look.rCard,
          child: InkWell(
            borderRadius: look.rCard,
            onTap: () => openRoom(context, voc.myChannel!),
            child: Padding(
              padding: const EdgeInsets.fromLTRB(14, 8, 10, 8),
              child: Row(children: [
                SpeakBars(on: talking.isNotEmpty || voc.meTalking),
                const SizedBox(width: 12),
                Expanded(
                  child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Text(room?.name ?? '', maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: c.text, fontSize: F.body, fontWeight: FontWeight.w700, height: 1.35)),
                    Text(sub, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: hint ? c.badText : c.dim, fontSize: F.small, height: 1.35)),
                  ]),
                ),
                const SizedBox(width: 8),
                if (voc.ptt)
                  const HoldToTalk(compact: true)
                else
                  RoundButton(
                    icon: voc.muted ? VocIcons.micOff : VocIcons.mic,
                    tip: t(voc.muted ? 'unmute' : 'mute'),
                    back: voc.muted ? c.badSoft : c.raised,
                    color: voc.muted ? c.badText : c.text,
                    onTap: () => voc.cmd('mute', {'on': !voc.muted}),
                  ),
                const SizedBox(width: 8),
                RoundButton(icon: VocIcons.leave, solid: true, tip: t('leave'), back: c.badFill, color: Colors.white, onTap: () => voc.cmd('leave')),
              ]),
            ),
          ),
        ),
      ),
    );
  }
}

/// 圆按钮（语音条上的闭麦、离开）
class RoundButton extends StatelessWidget {
  const RoundButton({super.key, required this.icon, required this.tip, required this.onTap, required this.back, required this.color, this.solid = false});
  final VocIcons icon;
  final String tip;
  final VoidCallback onTap;
  final Color back, color;
  final bool solid;

  @override
  Widget build(BuildContext context) => Tooltip(
        message: tip,
        child: Material(
          color: back,
          shape: const CircleBorder(),
          child: InkWell(customBorder: const CircleBorder(), onTap: onTap, child: SizedBox.square(dimension: 44, child: Center(child: Ic(icon, size: 22, color: color, solid: solid)))),
        ),
      );
}

/// 进频道：先要麦克风权限、准备好通话音频，然后打开房间页
Future<void> joinChannel(BuildContext context, int channel) async {
  if (voc.myChannel == channel) return openRoom(context, channel);
  if (!await voc.requestMic()) {
    if (context.mounted) snack(context, t('mic_denied'));
    return;
  }
  final ch = voc.channels.where((c) => c.id == channel).firstOrNull;
  voc.voiceTitle = 'VOC · ${t('in_voice')}';
  voc.voiceText = '${voc.serverName} · ${ch?.name ?? ''}';
  await voc.prepareVoice();
  final e = voc.cmd('join', {'channel': channel});
  if (!context.mounted) return;
  e == null ? openRoom(context, channel) : snack(context, e);
}

class ChannelsTab extends VocView {
  const ChannelsTab({super.key});

  @override
  Widget build(BuildContext context) {
    final c = context.c;
    final chans = voc.channels;
    if (chans.isEmpty) {
      return Center(child: Padding(padding: const EdgeInsets.all(28), child: Text(t('empty_server'), textAlign: TextAlign.center, style: TextStyle(color: c.faint))));
    }
    return Material(
      type: MaterialType.transparency,
      child: ListView.separated(
        padding: const EdgeInsets.symmetric(vertical: 4),
        itemCount: chans.length,
        separatorBuilder: (_, _) => Divider(height: 1, thickness: 1, indent: 14, endIndent: 14, color: c.line),
        itemBuilder: (context, i) => _row(context, chans[i]),
      ),
    );
  }

  Widget _row(BuildContext context, Channel ch) {
    final c = context.c;
    final people = voc.inChannel(ch.id);
    final mine = voc.myChannel == ch.id;
    final others = people.where((u) => u.id != voc.me).toList();
    final sub = people.isEmpty
        ? t('nobody')
        : mine
            ? (others.isEmpty ? t('only_you') : t('you_here', {'n': people.length}))
            : namesOf(people);
    final sharer = people.where((u) => u.sharing).firstOrNull;
    return Semantics(
      button: true,
      label: '${ch.name}, $sub',
      hint: mine ? null : t('join'),
      child: InkWell(
        onTap: () => joinChannel(context, ch.id),
        onLongPress: people.isEmpty ? null : () => showPeople(context, ch.id),
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 64),
          child: Padding(
            padding: const EdgeInsets.only(left: 14, right: 6),
            child: Row(children: [
              Ic(VocIcons.speaker, size: 22, color: mine ? c.accentText : c.dim),
              const SizedBox(width: 12),
              Expanded(
                child: ExcludeSemantics(
                  child: Padding(
                    padding: const EdgeInsets.symmetric(vertical: 10),
                    child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
                      Text(ch.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: mine ? c.accentText : c.text, fontSize: F.body, fontWeight: FontWeight.w700, height: 1.35)),
                      Text(sub, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: mine ? c.dim : c.faint, fontSize: F.small, height: 1.35)),
                    ]),
                  ),
                ),
              ),
              if (sharer != null) Padding(padding: const EdgeInsets.only(left: 8), child: Ic(sharer.camera ? VocIcons.camera : VocIcons.screen, size: 18, color: c.accentText)),
              // 点头像看都有谁（调音量、私聊），不用先进频道
              if (others.isNotEmpty)
                Semantics(
                  button: true,
                  label: namesOf(people),
                  excludeSemantics: true,
                  child: InkResponse(
                    onTap: () => showPeople(context, ch.id),
                    radius: 40,
                    child: Padding(padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 12), child: AvatarStack(others, back: c.bg)),
                  ),
                )
              else
                const SizedBox(width: 8),
            ]),
          ),
        ),
      ),
    );
  }
}

/// 某个频道里的人（从底下弹出）
void showPeople(BuildContext context, int channel) {
  showModalBottomSheet(
    context: context,
    showDragHandle: true,
    isScrollControlled: true,
    constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.8, maxWidth: 640),
    builder: (_) => ListenableBuilder(
      listenable: voc,
      builder: (context, _) {
        final c = context.c;
        final ch = voc.channels.where((x) => x.id == channel).firstOrNull;
        return SafeArea(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(18, 0, 10, 6),
              child: Row(children: [
                Expanded(child: Text(ch?.name ?? '', maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: c.text, fontSize: F.h2, fontWeight: FontWeight.w700))),
                if (ch != null && voc.myChannel != channel)
                  FilledButton(
                    onPressed: () {
                      Navigator.pop(context);
                      joinChannel(navKey.currentContext!, channel);
                    },
                    child: Text(t('join')),
                  ),
              ]),
            ),
            Flexible(child: ListView(shrinkWrap: true, padding: const EdgeInsets.only(bottom: 10), children: [for (final u in voc.inChannel(channel)) PersonRow(u)])),
          ]),
        );
      },
    ),
  );
}

class MessagesTab extends VocView {
  const MessagesTab({super.key});

  /// 列表里的一句预览
  static String preview(ChatLine? l, {bool names = true}) {
    if (l == null) return '';
    final text = l.isImage ? '[${t('photo')}]' : (l.poll != null ? l.poll!.question : l.text.replaceAll('\n', ' '));
    return l.system || !names ? text : '${l.from}${lang == Lang.en ? ': ' : '：'}$text';
  }

  @override
  Widget build(BuildContext context) {
    final c = context.c;
    final room = voc.myRoom;
    final dms = [...voc.dms]..sort((a, b) => (b.lines.lastOrNull?.ts ?? 0).compareTo(a.lines.lastOrNull?.ts ?? 0));
    final fresh = voc.users.where((u) => u.id != voc.me && !dms.any((d) => d.peer == u.id)).toList();
    Widget head(String text) => Padding(
          padding: const EdgeInsets.fromLTRB(16, 18, 16, 6),
          child: Semantics(header: true, child: Text(text, style: TextStyle(color: c.dim, fontSize: F.small, fontWeight: FontWeight.w600))),
        );
    return Material(
      type: MaterialType.transparency,
      child: ListView(padding: const EdgeInsets.only(top: 6, bottom: 16), children: [
        ChatRow(
          icon: VocIcons.hash,
          title: room == null ? t('room_chat') : '${t('room_chat')}  ${room.name}',
          sub: room == null ? t('room_needed') : (voc.room.isEmpty ? t('who_room') : preview(voc.room.last)),
          wrap: room == null,
          last: room == null ? null : voc.room.lastOrNull,
          unread: room == null ? 0 : voc.unreadRoom,
          onTap: room == null ? null : () => openChat(context, const Place.room()),
        ),
        ChatRow(
          icon: VocIcons.users,
          title: t('everyone'),
          sub: voc.chat.isEmpty ? t('who_all') : preview(voc.chat.last),
          last: voc.chat.lastOrNull,
          unread: voc.unreadAll,
          onTap: () => openChat(context, const Place.all()),
        ),
        head(t('dms')),
        if (dms.isEmpty) Padding(padding: const EdgeInsets.fromLTRB(16, 2, 16, 0), child: Text(t('no_dms'), style: TextStyle(color: c.faint, fontSize: F.small))),
        for (final d in dms)
          ChatRow(
            user: voc.user(d.peer),
            title: voc.user(d.peer)?.name ?? d.name,
            sub: preview(d.lines.lastOrNull, names: false),
            last: d.lines.lastOrNull,
            unread: d.unread,
            onTap: () => openChat(context, Place.dm(d.peer, d.name)),
          ),
        // 谁都能直接发私聊，不用先在频道里找到他
        if (fresh.isNotEmpty) ...[head(t('others_online')), for (final u in fresh) PersonRow(u, onTap: () => openChat(context, Place.dm(u.id, u.name)))],
      ]),
    );
  }
}

/// 消息列表的一行
class ChatRow extends StatelessWidget {
  const ChatRow({super.key, this.icon, this.user, required this.title, required this.sub, this.last, this.unread = 0, this.wrap = false, required this.onTap});
  final VocIcons? icon;
  final Member? user;
  final String title, sub;
  final ChatLine? last;
  final int unread;

  /// 说明文字：放不下就换行
  final bool wrap;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    final off = onTap == null;
    return InkWell(
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 9),
        child: Row(children: [
          if (icon != null)
            Container(width: 42, height: 42, alignment: Alignment.center, decoration: BoxDecoration(color: off ? c.raised : c.soft, borderRadius: look.avaRadius(42)), child: Ic(icon!, size: 22, color: off ? c.faint : c.accentText))
          else
            Avatar(name: title, user: user, size: 42),
          const SizedBox(width: 12),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Row(children: [
                Expanded(child: Text(title, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: off ? c.dim : c.text, fontSize: F.body, fontWeight: FontWeight.w600, height: 1.35))),
                if (last != null) Padding(padding: const EdgeInsets.only(left: 8), child: Text(clock(last!.ts), style: TextStyle(color: c.faint, fontSize: F.tab))),
              ]),
              Row(children: [
                Expanded(
                  child: Text(sub, maxLines: wrap ? 3 : 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: unread > 0 ? c.text : c.faint, fontSize: F.small, height: 1.4)),
                ),
                if (unread > 0) Padding(padding: const EdgeInsets.only(left: 8), child: Count(unread)),
              ]),
            ]),
          ),
        ]),
      ),
    );
  }
}

/// 开着摄像头时右下角的自己的小画面（第 104 项）：拖动换位置，点一下放大 / 缩小
class SelfPreviewView extends StatefulWidget {
  const SelfPreviewView({super.key, required this.p});
  final SelfPreview p;
  @override
  State<SelfPreviewView> createState() => _SelfPreviewViewState();
}

class _SelfPreviewViewState extends State<SelfPreviewView> {
  Offset? _pos;
  bool _big = false;
  bool _flipping = false;

  Future<void> _flip() async {
    setState(() => _flipping = true);
    final e = await voc.flipCamera();
    if (!mounted) return;
    setState(() => _flipping = false);
    if (e != null) snack(context, '${t('flip_failed')}$e');
  }

  @override
  Widget build(BuildContext context) {
    final look = context.look;
    final p = widget.p;
    final turns = (p.sensor ~/ 90) % 4;
    // 转过之后的宽高比
    final aspect = turns.isOdd ? p.height / p.width : p.width / p.height;
    return LayoutBuilder(builder: (context, box) {
      // 横着拿手机时中间很矮：放不下就按比例缩小，不压到底下的按钮
      final h = math.min((_big ? 180.0 : 104.0) / aspect, math.max(64.0, box.maxHeight - 16));
      final w = h * aspect;
      final maxX = (box.maxWidth - w - 8).clamp(8.0, double.infinity);
      final maxY = (box.maxHeight - h - 8).clamp(8.0, double.infinity);
      // 默认在右下角：上面是「在共享，观看」和大家的头像，不能盖住
      final pos = _pos ?? Offset(maxX, maxY);
      final at = Offset(pos.dx.clamp(8.0, maxX), pos.dy.clamp(8.0, maxY));
      Widget view = Texture(textureId: p.texture);
      if (turns != 0) view = RotatedBox(quarterTurns: turns, child: view);
      if (p.front) view = Transform.flip(flipX: true, child: view);
      return Stack(children: [
        Positioned(
          left: at.dx,
          top: at.dy,
          width: w,
          height: h,
          child: GestureDetector(
            onTap: () => setState(() => _big = !_big),
            onPanUpdate: (d) => setState(() => _pos = at + d.delta),
            child: Container(
              decoration: BoxDecoration(borderRadius: look.rCtl, border: Border.all(color: look.c.line, width: 1.5), boxShadow: const [BoxShadow(color: Color(0x66000000), blurRadius: 12, offset: Offset(0, 4))]),
              child: ClipRRect(
                borderRadius: look.rCtl,
                child: Stack(fit: StackFit.expand, children: [
                  Semantics(label: t('self_preview'), child: view),
                  // 翻转前后摄像头（第 105 项）
                  Positioned(
                    right: 2,
                    bottom: 2,
                    child: Tooltip(
                      message: t('flip_camera'),
                      child: InkResponse(
                        radius: 24,
                        onTap: _flipping ? null : _flip,
                        child: Padding(
                          padding: const EdgeInsets.all(6),
                          child: Container(
                            width: 32,
                            height: 32,
                            alignment: Alignment.center,
                            decoration: const BoxDecoration(color: Color(0x99000000), shape: BoxShape.circle),
                            child: _flipping ? const SizedBox.square(dimension: 18, child: CircularProgressIndicator(strokeWidth: 2, color: Colors.white)) : const Ic(VocIcons.flip, size: 18, color: Colors.white),
                          ),
                        ),
                      ),
                    ),
                  ),
                ]),
              ),
            ),
          ),
        ),
      ]);
    });
  }
}
