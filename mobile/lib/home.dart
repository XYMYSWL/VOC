// 登录后的主界面：频道（谁在哪、进出语音）+ 消息（频道聊天、私聊）+ 底部语音条
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'chat.dart';
import 'main.dart';
import 'native.dart';
import 'strings.dart';
import 'watch.dart';
import 'widgets.dart';

class HomePage extends StatefulWidget {
  const HomePage({super.key});

  @override
  State<HomePage> createState() => _HomePageState();
}

class _HomePageState extends State<HomePage> with WidgetsBindingObserver {
  int _tab = 0;

  // 状态（成员、频道、聊天）一变就重画：HomePage 是 const，上层重画时不会带着它重画
  @override
  void initState() {
    super.initState();
    voc.addListener(_changed);
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    voc.removeListener(_changed);
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  // 回到前台时麦克风还没开起来：再试一次（第 101 项）
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed && voc.audioError != null) voc.retryAudio();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  void _snack(String text) => ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));

  Future<void> _join(int channel) async {
    if (!await voc.requestMic()) {
      _snack(t('mic_denied'));
      return;
    }
    final ch = voc.channels.where((c) => c.id == channel).firstOrNull;
    voc.voiceTitle = 'VOC · ${t('in_voice')}';
    voc.voiceText = '${voc.serverName} · ${ch?.name ?? ''}';
    await voc.prepareVoice();
    final e = voc.cmd('join', {'channel': channel});
    if (e != null) _snack(e);
  }

  void _openDm(Member u) {
    if (u.id == voc.me) return;
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => ChatPage(peer: u.id, title: u.name)));
  }

  @override
  Widget build(BuildContext context) {
    final unread = voc.dms.fold<int>(0, (a, d) => a + d.unread);
    return Scaffold(
      appBar: AppBar(
        backgroundColor: VocColors.bg,
        titleSpacing: 16,
        title: Row(children: [
          const VocLogo(size: 28),
          const SizedBox(width: 10),
          Expanded(child: Text(voc.serverName.isEmpty ? 'VOC' : voc.serverName, overflow: TextOverflow.ellipsis)),
        ]),
        actions: [IconButton(icon: const Icon(Icons.settings_rounded), tooltip: t('settings'), onPressed: _settings)],
      ),
      body: Stack(children: [
        IndexedStack(index: _tab, children: [_channels(), MessagesTab()]),
        if (voc.myShare == 'camera' && voc.preview != null) SelfPreviewView(p: voc.preview!),
      ]),
      bottomNavigationBar: Column(mainAxisSize: MainAxisSize.min, children: [
        if (voc.myChannel != null) VoiceBar(),
        NavigationBar(
          backgroundColor: VocColors.panel,
          selectedIndex: _tab,
          onDestinationSelected: (i) => setState(() => _tab = i),
          destinations: [
            NavigationDestination(icon: const Icon(Icons.graphic_eq_rounded), label: t('channels')),
            NavigationDestination(icon: Badge(isLabelVisible: unread > 0, label: Text('$unread'), child: const Icon(Icons.chat_bubble_outline_rounded)), label: t('messages')),
          ],
        ),
      ]),
    );
  }

  Widget _channels() {
    final chans = voc.channels;
    final users = voc.users;
    if (chans.isEmpty) return Center(child: Text(t('empty_server'), style: const TextStyle(color: VocColors.dim)));
    return ListView(
      padding: const EdgeInsets.fromLTRB(12, 8, 12, 16),
      children: [
        if (voc.myChannel == null)
          Padding(padding: const EdgeInsets.fromLTRB(6, 4, 6, 10), child: Text(t('tap_to_join'), style: const TextStyle(color: VocColors.dim))),
        if (voc.audioError != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(6, 0, 6, 10),
            child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Expanded(child: Text(voc.audioError!, style: const TextStyle(color: VocColors.danger))),
              TextButton(onPressed: () => voc.retryAudio(), child: Text(t('retry'))),
            ]),
          ),
        if (voc.saveError != null)
          Padding(padding: const EdgeInsets.fromLTRB(6, 0, 6, 10), child: Text(voc.saveError!, style: const TextStyle(color: VocColors.danger))),
        for (final c in chans) _channelCard(c, users.where((u) => u.channel == c.id).toList()),
      ],
    );
  }

  Widget _channelCard(Channel c, List<Member> inside) {
    final mine = voc.myChannel == c.id;
    return Card(
      color: mine ? VocColors.card : VocColors.panel,
      margin: const EdgeInsets.only(bottom: 10),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16), side: BorderSide(color: mine ? VocColors.accent.withValues(alpha: 0.6) : VocColors.line)),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: mine ? null : () => _join(c.id),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 12, 10, 12),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Row(children: [
              Icon(Icons.volume_up_rounded, size: 18, color: mine ? VocColors.teal : VocColors.dim),
              const SizedBox(width: 8),
              Expanded(child: Text(c.name, style: const TextStyle(fontSize: 16, fontWeight: FontWeight.w600))),
              if (inside.isNotEmpty) Text(t('members', {'n': inside.length}), style: const TextStyle(color: VocColors.dim, fontSize: 12)),
              const SizedBox(width: 6),
              if (!mine) TextButton(onPressed: () => _join(c.id), child: Text(t('join'))),
            ]),
            if (inside.isNotEmpty) const SizedBox(height: 6),
            for (final u in inside) _memberRow(u, c),
          ]),
        ),
      ),
    );
  }

  Widget _memberRow(Member u, Channel c) {
    final isMe = u.id == voc.me;
    final speaking = isMe ? voc.meTalking : voc.speaking.contains(u.id);
    final changed = !isMe && u.changed;
    final r = u.route;
    final routeText = r == null
        ? null
        : switch (r.now) {
            'direct' => t('route_now_direct', {'ms': r.ms}),
            'via' => t('route_now_via', {'x': r.via ?? '?', 'ms': r.ms}),
            'punching' => t('route_now_punching'),
            _ => t('route_now_server'),
          };
    final what = u.sharing ? (u.camera ? t('camera_on') : t('sharing')) : (u.music != null ? t('music', {'x': u.music!}) : null);
    final sub = changed ? t('id_changed') : [what, routeText].whereType<String>().join(' · ');
    final canWatch = !isMe && u.sharing && voc.myChannel == c.id && voc.canVideo;
    return InkWell(
      borderRadius: BorderRadius.circular(10),
      onTap: isMe ? null : () => changed ? _verify(u) : _openDm(u),
      onLongPress: isMe ? null : () => _memberSheet(u),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 4),
        child: Row(children: [
          Avatar(name: u.name, id: u.id, size: 30, speaking: speaking && !u.muted, image: voc.avatarOf(u), status: u.status),
          const SizedBox(width: 10),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text.rich(TextSpan(children: [
                TextSpan(text: u.name, style: TextStyle(color: nameColor(u.color))),
                if (u.title != null && u.title!.isNotEmpty) TextSpan(text: '  ${u.title}', style: const TextStyle(color: VocColors.dim, fontSize: 12)),
                if (isMe) TextSpan(text: ' ${t('me')}', style: const TextStyle(color: VocColors.dim)),
                if (c.commander == u.id) const WidgetSpan(child: Padding(padding: EdgeInsets.only(left: 6), child: Icon(Icons.campaign_rounded, size: 16, color: VocColors.violet))),
              ])),
              if (sub.isNotEmpty) Text(sub, style: TextStyle(color: changed ? VocColors.danger : VocColors.dim, fontSize: 12)),
            ]),
          ),
          if (changed)
            IconButton(
              tooltip: t('verify_title'),
              visualDensity: VisualDensity.compact,
              onPressed: () => _verify(u),
              icon: const Icon(Icons.gpp_maybe_rounded, color: VocColors.danger),
            ),
          if (canWatch)
            TextButton.icon(
              style: TextButton.styleFrom(visualDensity: VisualDensity.compact),
              onPressed: () => Navigator.of(context).push(MaterialPageRoute(builder: (_) => WatchPage(peer: u.id, name: u.name))),
              icon: const Icon(Icons.visibility_rounded, size: 18),
              label: Text(t('watch')),
            ),
          if (u.muted) const Padding(padding: EdgeInsets.only(left: 4), child: Icon(Icons.mic_off_rounded, size: 18, color: VocColors.danger)),
          if (u.deafened) const Padding(padding: EdgeInsets.only(left: 4), child: Icon(Icons.headset_off_rounded, size: 18, color: VocColors.danger)),
          if (!isMe)
            IconButton(
              tooltip: t('member_options'),
              visualDensity: VisualDensity.compact,
              onPressed: () => _memberSheet(u),
              icon: const Icon(Icons.tune_rounded, size: 20, color: VocColors.dim),
            ),
        ]),
      ),
    );
  }

  /// 长按成员或点他右边的按钮：他的音量（第 109 项）、和他的线路（第 104 项），和电脑版右键菜单一样
  void _memberSheet(Member u) {
    final vol = [...u.volumes];
    showModalBottomSheet(
      context: context,
      backgroundColor: VocColors.panel,
      showDragHandle: true,
      isScrollControlled: true,
      builder: (c) => StatefulBuilder(builder: (c, set) {
        final now = voc.users.where((x) => x.id == u.id).firstOrNull ?? u;
        final r = now.route;
        Widget volume(String label, int i, String kind) => VolumeRow(
              label: label,
              gain: vol[i],
              onChanged: (v, save) {
                final e = voc.cmd('volume', {'user': u.id, 'vol': v, 'kind': kind, 'save': save});
                if (e != null && save) _snack(e);
                set(() => vol[i] = v);
              },
            );
        void apply({String? voice, String? video, bool? hide}) {
          if (r == null) return;
          final e = voc.cmd('set_route', {'user': u.id, 'voice': voice ?? r.voice, 'video': video ?? r.video, 'hide_ip': hide ?? r.hideIp});
          if (e != null) _snack(e);
          set(() {});
        }

        Widget seg(String value, void Function(String) on) => SegmentedButton<String>(
              showSelectedIcon: false,
              segments: [
                ButtonSegment(value: 'auto', label: Text(t('route_auto'))),
                ButtonSegment(value: 'direct', label: Text(t('route_direct'))),
                ButtonSegment(value: 'server', label: Text(t('route_server'))),
              ],
              selected: {value},
              onSelectionChanged: (s) => on(s.first),
            );
        return SafeArea(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 16),
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(u.name, style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w600)),
              const SizedBox(height: 12),
              Text(t('volume'), style: const TextStyle(fontSize: 15, fontWeight: FontWeight.w600)),
              volume(t('volume_voice'), 0, 'voice'),
              if (now.sharing && !now.camera) volume(t('volume_share'), 1, 'share'),
              if (now.music != null) volume(t('volume_music'), 2, 'music'),
              Text(t('volume_help'), style: const TextStyle(color: VocColors.dim, fontSize: 12)),
              if (r != null) ...[
                const SizedBox(height: 18),
                Text(t('route_title'), style: const TextStyle(fontSize: 15, fontWeight: FontWeight.w600)),
                const SizedBox(height: 8),
                Text(t('voice_route'), style: const TextStyle(color: VocColors.dim, fontSize: 13)),
                const SizedBox(height: 6),
                seg(r.voice, (v) => apply(voice: v)),
                const SizedBox(height: 12),
                Text(t('video_route'), style: const TextStyle(color: VocColors.dim, fontSize: 13)),
                const SizedBox(height: 6),
                seg(r.video, (v) => apply(video: v)),
                const SizedBox(height: 6),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(t('hide_ip')),
                  subtitle: Text(t('hide_ip_desc'), style: const TextStyle(fontSize: 12)),
                  value: r.hideIp,
                  onChanged: (v) => apply(hide: v),
                ),
                Text(t('route_help'), style: const TextStyle(color: VocColors.dim, fontSize: 12)),
              ],
            ]),
          ),
        );
      }),
    );
  }

  /// 核对安全码（第 103 项）：对方的、我的，一致就信任
  Future<void> _verify(Member u) async {
    const mono = TextStyle(fontFamily: 'monospace', fontSize: 17, letterSpacing: 1);
    Widget code(String label, String value) => Padding(
          padding: const EdgeInsets.only(top: 10),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(label, style: const TextStyle(color: VocColors.dim, fontSize: 12)),
            const SizedBox(height: 4),
            Container(
              width: double.infinity,
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
              decoration: BoxDecoration(color: VocColors.bg, borderRadius: BorderRadius.circular(8)),
              child: SelectableText(value, style: mono),
            ),
          ]),
        );
    final ok = await showDialog<bool>(
      context: context,
      builder: (c) => AlertDialog(
        title: Text(t('verify_title')),
        content: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(t('verify_body', {'x': u.name})),
            const SizedBox(height: 6),
            Text(t('verify_how', {'x': u.name}), style: const TextStyle(color: VocColors.dim, fontSize: 13)),
            code(t('their_code', {'x': u.name}), u.safety ?? ''),
            code(t('my_code'), voc.mySafety),
            const SizedBox(height: 10),
            Text(t('verify_where', {'x': u.name}), style: const TextStyle(color: VocColors.dim, fontSize: 12)),
          ]),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(c, false), child: Text(t('later'))),
          FilledButton(onPressed: () => Navigator.pop(c, true), child: Text(t('trust_ok'))),
        ],
      ),
    );
    if (ok == true) {
      final e = voc.cmd('trust', {'user': u.id});
      if (e != null) _snack(e);
    }
  }

  void _settings() {
    double? dragDb; // 正在拖的阈值
    showModalBottomSheet(
      context: context,
      backgroundColor: VocColors.panel,
      showDragHandle: true,
      isScrollControlled: true,
      constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.88),
      builder: (c) => StatefulBuilder(builder: (c, set) {
        void sens({bool? auto, double? db, bool save = true}) {
          final e = voc.cmd('sensitivity', {'auto': auto ?? voc.vadAuto, 'db': ?db, 'save': save});
          if (e != null && save) _snack(e);
          set(() => dragDb = save ? null : db);
        }

        return SafeArea(
          child: ListView(shrinkWrap: true, children: [
            SwitchListTile(
              title: Text(t('push_to_talk')),
              subtitle: Text(t('push_to_talk_desc')),
              value: voc.ptt,
              onChanged: (v) {
                voc.cmd('ptt_mode', {'on': v});
                set(() {});
              },
            ),
            // 灵敏度（第 109 项）：按键说话时用不到
            if (!voc.ptt)
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 6, 16, 10),
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Row(children: [
                    Expanded(child: Text(t('sensitivity'), style: const TextStyle(fontSize: 16))),
                    SegmentedButton<bool>(
                      showSelectedIcon: false,
                      segments: [ButtonSegment(value: true, label: Text(t('sens_auto'))), ButtonSegment(value: false, label: Text(t('sens_manual')))],
                      selected: {voc.vadAuto},
                      onSelectionChanged: (s) => sens(auto: s.first),
                    ),
                  ]),
                  const SizedBox(height: 8),
                  if (voc.myChannel == null) Text(t('level_need_voice'), style: const TextStyle(color: VocColors.dim, fontSize: 12)) else const LevelMeter(),
                  if (!voc.vadAuto)
                    Row(children: [
                      Expanded(
                        child: Slider(
                          min: -80,
                          max: -10,
                          value: (dragDb ?? voc.vadDb).clamp(-80, -10),
                          semanticFormatterCallback: (v) => '${v.round()} dB',
                          onChanged: (v) => sens(db: v.roundToDouble(), save: false),
                          onChangeEnd: (v) => sens(db: v.roundToDouble()),
                        ),
                      ),
                      SizedBox(width: 56, child: Text('${(dragDb ?? voc.vadDb).round()} dB', textAlign: TextAlign.end, style: const TextStyle(color: VocColors.dim, fontSize: 13))),
                    ]),
                  const SizedBox(height: 4),
                  Text(t(voc.vadAuto ? 'sens_auto_desc' : 'sens_manual_desc'), style: const TextStyle(color: VocColors.dim, fontSize: 12)),
                ]),
              ),
            SwitchListTile(
              title: Text(t('denoise')),
              subtitle: Text(t('denoise_desc')),
              value: voc.denoise,
              onChanged: (v) {
                final e = voc.cmd('denoise', {'on': v});
                if (e != null) _snack(e);
                set(() {});
              },
            ),
            SwitchListTile(
              title: Text(t('speaker')),
              subtitle: Text(t('speaker_desc')),
              value: voc.speakerOn,
              onChanged: (v) {
                voc.setSpeaker(v);
                set(() {});
                setState(() {});
              },
            ),
            ListTile(
              title: Text(t('language')),
              trailing: SegmentedButton<Lang>(
                showSelectedIcon: false,
                segments: const [ButtonSegment(value: Lang.zh, label: Text('中文')), ButtonSegment(value: Lang.en, label: Text('EN')), ButtonSegment(value: Lang.ja, label: Text('日本語'))],
                selected: {lang},
                onSelectionChanged: (s) {
                  lang = s.first;
                  voc.cmd('lang', {'code': langCode(lang)});
                  set(() {});
                  setState(() {});
                },
              ),
            ),
            SwitchListTile(
              title: Text(t('p2p')),
              subtitle: Text(t('p2p_desc')),
              value: voc.p2p,
              onChanged: (v) {
                voc.cmd('set_p2p', {'on': v});
                set(() {});
              },
            ),
            SwitchListTile(
              title: Text(t('relay')),
              subtitle: Text(t('relay_desc')),
              value: voc.relay,
              onChanged: (v) {
                voc.cmd('set_relay', {'on': v});
                set(() {});
              },
            ),
            SwitchListTile(
              title: Text(t('share_p2p_only')),
              subtitle: Text(t('share_p2p_only_desc')),
              value: voc.shareP2pOnly,
              onChanged: (v) {
                voc.cmd('set_share_p2p_only', {'on': v});
                set(() {});
              },
            ),
            ListTile(
              leading: const Icon(Icons.shield_outlined),
              title: Text(t('my_code')),
              subtitle: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                SelectableText(voc.mySafety, style: const TextStyle(fontFamily: 'monospace', fontSize: 15, color: VocColors.text)),
                Text(t('my_code_desc'), style: const TextStyle(fontSize: 12)),
              ]),
            ),
            ListTile(
              leading: const Icon(Icons.receipt_long_rounded),
              title: Text(t('copy_log')),
              subtitle: Text(t('copy_log_desc'), style: const TextStyle(fontSize: 12)),
              onTap: () {
                Clipboard.setData(ClipboardData(text: voc.readLog()));
                Navigator.pop(c);
                _snack(t('copied'));
              },
            ),
            ListTile(leading: const Icon(Icons.logout_rounded), title: Text(t('sign_out')), onTap: () {
              Navigator.pop(c);
              voc.clearMedia();
              voc.cmd('logout');
            }),
            ListTile(leading: const Icon(Icons.key_off_rounded), title: Text(t('forget_code')), onTap: () {
              voc.cmd('forget_code');
              Navigator.pop(c);
            }),
            Padding(padding: const EdgeInsets.fromLTRB(16, 8, 16, 16), child: Text(t('about'), style: const TextStyle(color: VocColors.dim, fontSize: 12))),
          ]),
        );
      }),
    );
  }
}

/// 底部语音条：在哪个频道、闭麦、静音、按住说话、离开
class VoiceBar extends StatelessWidget {
  const VoiceBar({super.key});

  @override
  Widget build(BuildContext context) {
    final ch = voc.channels.where((c) => c.id == voc.myChannel).firstOrNull;
    return Container(
      color: VocColors.card,
      padding: const EdgeInsets.fromLTRB(14, 8, 10, 8),
      child: Row(children: [
        Icon(Icons.graphic_eq_rounded, color: voc.meTalking ? VocColors.teal : VocColors.dim),
        const SizedBox(width: 8),
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
            Text(t('in_voice'), style: const TextStyle(color: VocColors.teal, fontSize: 12)),
            Text(ch?.name ?? '', overflow: TextOverflow.ellipsis, style: const TextStyle(fontWeight: FontWeight.w600)),
          ]),
        ),
        if (voc.ptt)
          Listener(
            onPointerDown: (_) => voc.cmd('ptt', {'down': true}),
            onPointerUp: (_) => voc.cmd('ptt', {'down': false}),
            onPointerCancel: (_) => voc.cmd('ptt', {'down': false}),
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
              decoration: BoxDecoration(color: voc.meTalking ? VocColors.teal : VocColors.accent, borderRadius: BorderRadius.circular(22)),
              child: Text(t('hold_to_talk'), style: const TextStyle(fontWeight: FontWeight.w600, color: Colors.white)),
            ),
          ),
        if (voc.canShareScreen)
          IconButton(
            tooltip: voc.myShare == 'screen' ? t('stop_share') : t('share_screen'),
            icon: Icon(voc.myShare == 'screen' ? Icons.stop_screen_share_rounded : Icons.screen_share_rounded, color: voc.myShare == 'screen' ? VocColors.teal : null),
            onPressed: () => _toggleShare(context, null),
          ),
        if (voc.canVideo) ...[
          IconButton(
            tooltip: voc.myShare == 'camera' ? t('stop_camera') : t('camera'),
            icon: Icon(voc.myShare == 'camera' ? Icons.videocam_off_rounded : Icons.videocam_rounded, color: voc.myShare == 'camera' ? VocColors.teal : null),
            onPressed: () => _toggleShare(context, true),
          ),
        ],
        IconButton(
          tooltip: voc.muted ? t('unmute') : t('mute'),
          icon: Icon(voc.muted ? Icons.mic_off_rounded : Icons.mic_rounded, color: voc.muted ? VocColors.danger : null),
          onPressed: () => voc.cmd('mute', {'on': !voc.muted}),
        ),
        IconButton(
          tooltip: voc.deafened ? t('undeafen') : t('deafen'),
          icon: Icon(voc.deafened ? Icons.headset_off_rounded : Icons.headset_rounded, color: voc.deafened ? VocColors.danger : null),
          onPressed: () => voc.cmd('deafen', {'on': !voc.deafened}),
        ),
        IconButton.filled(
          style: IconButton.styleFrom(backgroundColor: VocColors.danger),
          tooltip: t('leave'),
          icon: const Icon(Icons.call_end_rounded, color: Colors.white),
          onPressed: () => voc.cmd('leave'),
        ),
      ]),
    );
  }
}

/// 共享屏幕（front == null）/ 摄像头：在共享同一种就停，否则（换一种也行）开始
Future<void> _toggleShare(BuildContext context, bool? front) async {
  final kind = front == null ? 'screen' : 'camera';
  final messenger = ScaffoldMessenger.of(context);
  if (voc.myShare == kind) {
    await voc.shareStop();
    return;
  }
  if (voc.myShare != null) await voc.shareStop();
  final e = await voc.share(cameraFront: front);
  if (e != null && e.isNotEmpty) messenger.showSnackBar(SnackBar(content: Text(t('share_failed', {'e': e}))));
}

class MessagesTab extends StatelessWidget {
  const MessagesTab({super.key});

  @override
  Widget build(BuildContext context) {
    final dms = voc.dms;
    final ch = voc.channels.where((c) => c.id == voc.myChannel).firstOrNull;
    return ListView(padding: const EdgeInsets.symmetric(vertical: 8), children: [
      ListTile(
        leading: const CircleAvatar(backgroundColor: VocColors.card, child: Icon(Icons.tag_rounded, color: VocColors.accent)),
        title: Text(t('channel_chat')),
        subtitle: Text(ch?.name ?? t('chat_need_channel'), style: const TextStyle(color: VocColors.dim)),
        onTap: ch == null ? null : () => Navigator.of(context).push(MaterialPageRoute(builder: (_) => ChatPage(peer: null, title: ch.name))),
      ),
      const Divider(color: VocColors.line),
      Padding(padding: const EdgeInsets.fromLTRB(16, 8, 16, 4), child: Text(t('dms'), style: const TextStyle(color: VocColors.dim))),
      if (dms.isEmpty) Padding(padding: const EdgeInsets.all(16), child: Text(t('no_dms'), style: const TextStyle(color: VocColors.dim))),
      for (final d in dms)
        ListTile(
          leading: Avatar(name: d.name, id: d.peer),
          title: Text(d.name),
          subtitle: Text(d.lines.isEmpty ? '' : d.lines.last.text, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(color: VocColors.dim)),
          trailing: d.unread > 0 ? Badge(label: Text('${d.unread}')) : null,
          onTap: () => Navigator.of(context).push(MaterialPageRoute(builder: (_) => ChatPage(peer: d.peer, title: d.name))),
        ),
    ]);
  }
}

/// 开着摄像头时右上角的自己的小画面（第 104 项）：拖动换位置，点一下放大 / 缩小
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
    if (e != null) ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('${t('flip_failed')}$e')));
  }

  @override
  Widget build(BuildContext context) {
    final p = widget.p;
    final turns = (p.sensor ~/ 90) % 4;
    // 转过之后的宽高比
    final aspect = turns.isOdd ? p.height / p.width : p.width / p.height;
    final w = _big ? 180.0 : 104.0;
    final h = w / aspect;
    return LayoutBuilder(builder: (context, box) {
      final maxX = (box.maxWidth - w - 8).clamp(8.0, double.infinity);
      final maxY = (box.maxHeight - h - 8).clamp(8.0, double.infinity);
      final pos = _pos ?? Offset(maxX, 8);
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
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(12),
                border: Border.all(color: VocColors.line, width: 1.5),
                boxShadow: const [BoxShadow(color: Color(0x66000000), blurRadius: 12, offset: Offset(0, 4))],
              ),
              child: ClipRRect(
                borderRadius: BorderRadius.circular(11),
                child: Stack(fit: StackFit.expand, children: [
                  Semantics(label: t('self_preview'), child: view),
                  // 翻转前后摄像头（第 105 项）
                  Positioned(
                    right: 4,
                    bottom: 4,
                    child: Material(
                      color: const Color(0x99000000),
                      shape: const CircleBorder(),
                      child: InkWell(
                        customBorder: const CircleBorder(),
                        onTap: _flipping ? null : _flip,
                        child: Tooltip(
                          message: t('flip_camera'),
                          child: Padding(
                            padding: const EdgeInsets.all(6),
                            child: _flipping
                                ? const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2, color: Colors.white))
                                : const Icon(Icons.cameraswitch_rounded, size: 18, color: Colors.white),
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
