// 聊天页：本频道、大家（第 110-C-16 条分开的）、私聊。消息端到端加密，关掉 VOC 就清空（和电脑版一样不存盘）。
// 第 104 项起：长按消息 → 表情回应 / 回复 / 复制 / 编辑 / 撤回 / 结束投票；发图片、发起投票；名字颜色、称号、头像。
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'icons.dart';
import 'look.dart';
import 'main.dart';
import 'native.dart';
import 'person.dart';
import 'strings.dart';
import 'widgets.dart';

/// 能用的表情回应（和电脑版一样）
const reactionEmojis = ['👍', '😂', '❤', '😮', '😢', '👎'];

String clock(int ms) {
  final d = DateTime.fromMillisecondsSinceEpoch(ms);
  return '${d.hour.toString().padLeft(2, '0')}:${d.minute.toString().padLeft(2, '0')}';
}

enum PlaceKind { room, all, dm }

/// 在哪里聊
class Place {
  const Place.room() : this._(PlaceKind.room, null, '');
  const Place.all() : this._(PlaceKind.all, null, '');
  const Place.dm(int peer, String name) : this._(PlaceKind.dm, peer, name);
  const Place._(this.kind, this.peer, this.name);
  final PlaceKind kind;
  final int? peer;
  final String name;

  List<ChatLine> get lines => switch (kind) {
        PlaceKind.room => voc.room,
        PlaceKind.all => voc.chat,
        PlaceKind.dm => voc.dms.where((d) => d.peer == peer).firstOrNull?.lines ?? const [],
      };
  int get unread => switch (kind) {
        PlaceKind.room => voc.unreadRoom,
        PlaceKind.all => voc.unreadAll,
        PlaceKind.dm => voc.dms.where((d) => d.peer == peer).firstOrNull?.unread ?? 0,
      };
}

void openChat(BuildContext context, Place place) {
  Navigator.of(context).push(MaterialPageRoute(builder: (_) => ChatPage(place: place)));
}

class ChatPage extends StatefulWidget {
  const ChatPage({super.key, required this.place});
  final Place place;

  @override
  State<ChatPage> createState() => _ChatPageState();
}

class _ChatPageState extends State<ChatPage> with WidgetsBindingObserver {
  final _input = TextEditingController();
  final _focus = FocusNode();

  /// 正在回复 / 正在编辑的那条
  ChatLine? _replyTo, _editing;
  bool _picking = false, _closing = false;
  Place get _p => widget.place;
  bool get _dm => _p.kind == PlaceKind.dm;

  @override
  void initState() {
    super.initState();
    voc.addListener(_changed);
    WidgetsBinding.instance.addObserver(this);
    WidgetsBinding.instance.addPostFrameCallback((_) => _read());
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    voc.removeListener(_changed);
    _input.dispose();
    _focus.dispose();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) _read();
  }

  /// 真的在看这一页（在最上面、App 在前台）才算看过
  void _read() {
    final life = WidgetsBinding.instance.lifecycleState;
    if (!mounted || _p.unread == 0 || (life != null && life != AppLifecycleState.resumed) || ModalRoute.of(context)?.isCurrent == false) return;
    _dm ? voc.cmd('read_dm', {'peer': _p.peer}) : voc.cmd('read_chat', {'all': _p.kind == PlaceKind.all});
  }

  void _changed() {
    if (!mounted || _closing) return;
    // 离开了频道：本频道的聊天也跟着关掉
    if (_p.kind == PlaceKind.room && voc.myChannel == null) {
      _closing = true;
      Navigator.of(context).maybePop();
      return;
    }
    _read();
    setState(() {});
  }

  Map<String, dynamic> get _to => _dm ? {'to': _p.peer} : {};

  void _do(String op, Map<String, dynamic> args) {
    final e = voc.cmd(op, {...args, ..._to});
    if (e != null) snack(context, e);
  }

  void _send() {
    final text = _input.text.trim();
    if (text.isEmpty) return;
    final reply = _replyTo?.key;
    final e = _editing != null
        ? voc.cmd('edit', {'key': _editing!.key, 'text': text, ..._to})
        : _dm
            ? voc.cmd('dm', {'to': _p.peer, 'text': text, 'reply': reply})
            : voc.cmd('chat', {'text': text, 'reply': reply, 'all': _p.kind == PlaceKind.all});
    if (e != null) return snack(context, e);
    _input.clear();
    setState(() => _replyTo = _editing = null);
  }

  Future<void> _sendImage() async {
    if (_picking) return;
    _picking = true;
    try {
      final path = await voc.pickImage();
      if (path == null || !mounted) return;
      _do('send_image', {'path': path});
    } catch (e) {
      if (mounted) snack(context, '$e');
    } finally {
      _picking = false;
    }
  }

  Future<void> _newPoll() async {
    final r = await showDialog<(String, List<String>, bool)>(context: context, builder: (_) => const _NewPoll());
    if (r == null || !mounted) return;
    _do('poll', {'question': r.$1, 'options': r.$2, 'multi': r.$3, 'all': _p.kind == PlaceKind.all});
  }

  void _menu(ChatLine l) {
    final canAct = l.key != null && !l.system;
    _focus.unfocus();
    showModalBottomSheet(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      constraints: const BoxConstraints(maxWidth: 640),
      builder: (sheet) {
        final c = sheet.c;
        Widget item(VocIcons icon, String key, VoidCallback run, {bool bad = false}) => InkWell(
              onTap: () {
                Navigator.pop(sheet);
                run();
              },
              child: ConstrainedBox(
                constraints: const BoxConstraints(minHeight: 50),
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 22),
                  child: Row(children: [
                    Ic(icon, size: 22, color: bad ? c.badText : c.dim),
                    const SizedBox(width: 16),
                    Expanded(child: Text(t(key), style: TextStyle(color: bad ? c.badText : c.text, fontSize: F.body))),
                  ]),
                ),
              ),
            );
        return SafeArea(
          child: SingleChildScrollView(
            child: Column(mainAxisSize: MainAxisSize.min, children: [
              if (canAct)
                Padding(
                  padding: const EdgeInsets.fromLTRB(12, 0, 12, 8),
                  child: Row(mainAxisAlignment: MainAxisAlignment.spaceEvenly, children: [
                    for (final emo in reactionEmojis)
                      IconButton(
                        style: IconButton.styleFrom(backgroundColor: l.reactions.any((r) => r.$1 == emo && r.$2.contains(voc.me)) ? c.soft : null),
                        onPressed: () {
                          Navigator.pop(sheet);
                          _react(l, emo);
                        },
                        icon: Text(emo, textScaler: TextScaler.noScaling, style: const TextStyle(fontSize: 26, height: 1.2)),
                      ),
                  ]),
                ),
              if (canAct)
                item(VocIcons.reply, 'reply', () {
                  setState(() {
                    if (_editing != null) _input.clear();
                    _editing = null;
                    _replyTo = l;
                  });
                  _focus.requestFocus();
                }),
              if (!l.isImage)
                item(VocIcons.copy, 'copy', () {
                  Clipboard.setData(ClipboardData(text: l.poll?.question ?? l.text));
                  snack(context, t('copied'));
                }),
              if (canAct && l.mine && !l.isImage && l.poll == null)
                item(VocIcons.edit, 'edit', () {
                  setState(() {
                    _replyTo = null;
                    _editing = l;
                    _input.text = l.text;
                  });
                  _focus.requestFocus();
                }),
              if (canAct && l.mine && l.poll != null && !l.poll!.closed) item(VocIcons.lock, 'close_poll', () => _do('close_poll', {'key': l.key})),
              if (canAct && l.mine) item(VocIcons.undo, 'unsend', () => _do('recall', {'key': l.key}), bad: true),
              const SizedBox(height: 8),
            ]),
          ),
        );
      },
    );
  }

  void _react(ChatLine l, String emo) => _do('react', {'key': l.key, 'emoji': emo, 'on': !l.reactions.any((r) => r.$1 == emo && r.$2.contains(voc.me))});

  @override
  Widget build(BuildContext context) {
    final c = context.c;
    final lines = _p.lines;
    final peer = _dm ? voc.user(_p.peer!) : null;
    final title = switch (_p.kind) { PlaceKind.room => voc.myRoom?.name ?? t('room_chat'), PlaceKind.all => t('everyone'), PlaceKind.dm => peer?.name ?? _p.name };
    final who = t(switch (_p.kind) { PlaceKind.room => 'who_room', PlaceKind.all => 'who_all', PlaceKind.dm => 'who_dm' });
    final gone = _dm && peer == null;
    final banner = _editing != null
        ? (VocIcons.edit, t('editing'), _editing!.text)
        : _replyTo != null
            ? (VocIcons.reply, t('replying_to', {'x': _replyTo!.from}), MessagesText.of(_replyTo!))
            : null;
    return Frame(
      top: TopBar(
        lead: IcButton(VocIcons.back, tip: t('back'), color: c.sideText, onTap: () => Navigator.of(context).maybePop()),
        title: title,
        sub: who,
        actions: [
          if (peer != null)
            Padding(
              padding: const EdgeInsets.only(right: 8),
              child: Semantics(
                button: true,
                label: t('member_options'),
                child: InkResponse(onTap: () => showPerson(context, peer.id), radius: 26, child: Avatar(name: peer.name, user: peer, size: 36, back: c.side, speaking: voc.isSpeaking(peer))),
              ),
            ),
        ],
      ),
      body: Column(children: [
        const LostStrip(),
        Expanded(
          child: lines.isEmpty
              ? Center(child: Padding(padding: const EdgeInsets.all(28), child: Text(t('nobody_wrote'), textAlign: TextAlign.center, style: TextStyle(color: c.faint, fontSize: F.body))))
              : ListView.builder(
                  reverse: true, // 新消息贴着输入框（第 110-D-31 条）
                  padding: const EdgeInsets.fromLTRB(12, 10, 12, 10),
                  itemCount: lines.length,
                  itemBuilder: (_, i) {
                    final at = lines.length - 1 - i;
                    return _line(lines[at], at == 0 ? null : lines[at - 1]);
                  },
                ),
        ),
      ]),
      bottom: Container(
        decoration: BoxDecoration(color: c.panel, border: Border(top: BorderSide(color: c.line))),
        child: SafeArea(
          top: false,
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            if (banner != null)
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 4, 4, 0),
                child: Row(children: [
                  Ic(banner.$1, size: 20, color: c.accentText),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                      Text(banner.$2, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: c.accentText, fontSize: F.small, fontWeight: FontWeight.w600)),
                      Text(banner.$3, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: c.dim, fontSize: F.small)),
                    ]),
                  ),
                  IcButton(
                    VocIcons.close,
                    tip: t('cancel'),
                    size: 20,
                    onTap: () => setState(() {
                      if (_editing != null) _input.clear();
                      _replyTo = _editing = null;
                    }),
                  ),
                ]),
              ),
            if (gone)
              Padding(padding: const EdgeInsets.fromLTRB(16, 14, 16, 14), child: Text(t('dm_offline', {'x': _p.name}), textAlign: TextAlign.center, style: TextStyle(color: c.faint, fontSize: F.small)))
            else
              Padding(
                padding: const EdgeInsets.fromLTRB(4, 8, 8, 8),
                child: Row(crossAxisAlignment: CrossAxisAlignment.end, children: [
                  // 图片只发给一个频道或一个人，不发给整个服务器
                  if (_p.kind != PlaceKind.all) IcButton(VocIcons.image, tip: t('photo'), onTap: _editing == null ? _sendImage : null) else const SizedBox(width: 6),
                  IcButton(VocIcons.poll, tip: t('new_poll'), onTap: _editing == null ? _newPoll : null),
                  const SizedBox(width: 2),
                  Expanded(
                    child: TextField(
                      controller: _input,
                      focusNode: _focus,
                      minLines: 1,
                      maxLines: 5,
                      textInputAction: TextInputAction.send,
                      onSubmitted: (_) => _send(),
                      style: TextStyle(color: c.text, fontSize: F.body, height: 1.35),
                      decoration: InputDecoration(
                        hintText: _p.kind == PlaceKind.all ? t('msg_all', {'n': voc.users.length}) : t('msg_to', {'x': title}),
                        hintMaxLines: 1,
                        isDense: true,
                        contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Tooltip(
                    message: t('send'),
                    child: Material(
                      color: c.accent,
                      borderRadius: context.look.rBtn,
                      child: InkWell(borderRadius: context.look.rBtn, onTap: _send, child: SizedBox.square(dimension: 44, child: Center(child: Ic(VocIcons.send, size: 22, color: c.on)))),
                    ),
                  ),
                ]),
              ),
          ]),
        ),
      ),
    );
  }

  Widget _line(ChatLine l, ChatLine? before) {
    final look = context.look, c = look.c;
    if (l.system) {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 8, horizontal: 20),
        child: Text(l.text, textAlign: TextAlign.center, style: TextStyle(color: c.faint, fontSize: F.small, height: 1.4)),
      );
    }
    // 同一个人 5 分钟内接着说：不重复写名字
    final head = before == null || before.system || before.fromId != l.fromId || before.from != l.from || l.ts - before.ts > 5 * 60 * 1000;
    final who = voc.user(l.fromId);
    final maxW = MediaQuery.sizeOf(context).width * 0.76;
    final media = l.isImage && l.image != null;
    final bubble = GestureDetector(
      onLongPress: () => _menu(l),
      child: Container(
        constraints: BoxConstraints(maxWidth: maxW > 520 ? 520 : maxW, minWidth: 40),
        padding: media ? const EdgeInsets.all(4) : const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
        decoration: BoxDecoration(color: l.mine ? c.soft : c.raised, borderRadius: look.rCard),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          if (l.replyName != null)
            Container(
              margin: EdgeInsets.fromLTRB(media ? 8 : 0, media ? 6 : 2, 0, 6),
              padding: const EdgeInsets.fromLTRB(9, 1, 0, 1),
              decoration: BoxDecoration(border: Border(left: BorderSide(color: c.accentText, width: 3))),
              child: Text.rich(
                TextSpan(children: [TextSpan(text: '${l.replyName}  ', style: const TextStyle(fontWeight: FontWeight.w600)), TextSpan(text: l.replyText ?? '')]),
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(color: c.dim, fontSize: F.small, height: 1.35),
              ),
            ),
          if (media)
            _image(l)
          else if (l.poll != null)
            _poll(l)
          else
            Text.rich(
              TextSpan(children: [TextSpan(text: l.text), if (l.edited) TextSpan(text: ' ${t('edited')}', style: TextStyle(color: c.dim, fontSize: F.tab))]),
              style: TextStyle(color: c.text, fontSize: F.body, height: 1.4),
            ),
        ]),
      ),
    );
    final name = l.mine
        ? Text(clock(l.ts), style: TextStyle(color: c.faint, fontSize: F.tab))
        : Text.rich(
            TextSpan(children: [
              TextSpan(text: l.from, style: TextStyle(color: look.nameColor(who?.color) ?? c.dim, fontWeight: FontWeight.w700)),
              if (who?.title != null && who!.title!.isNotEmpty) TextSpan(text: '  ${who.title}', style: TextStyle(color: c.faint)),
              TextSpan(text: '  ${clock(l.ts)}', style: TextStyle(color: c.faint, fontSize: F.tab)),
            ]),
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(fontSize: F.small),
          );
    return Padding(
      padding: EdgeInsets.only(top: head ? 12 : 3),
      child: Row(
        mainAxisAlignment: l.mine ? MainAxisAlignment.end : MainAxisAlignment.start,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (!l.mine) ...[
            SizedBox(
              width: 34,
              child: head
                  ? GestureDetector(onTap: who == null ? null : () => showPerson(context, who.id), child: Avatar(name: l.from, user: who, size: 34, badge: false, speaking: who != null && voc.isSpeaking(who)))
                  : null,
            ),
            const SizedBox(width: 10),
          ],
          Flexible(
            child: Column(crossAxisAlignment: l.mine ? CrossAxisAlignment.end : CrossAxisAlignment.start, children: [
              if (head) Padding(padding: const EdgeInsets.only(bottom: 4), child: name),
              bubble,
              if (l.reactions.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 5),
                  child: Wrap(spacing: 5, runSpacing: 5, children: [
                    for (final r in l.reactions)
                      Semantics(
                        button: true,
                        selected: r.$2.contains(voc.me),
                        child: InkWell(
                          borderRadius: look.rCtl,
                          onTap: l.key == null ? null : () => _react(l, r.$1),
                          child: Container(
                            constraints: const BoxConstraints(minHeight: 28, minWidth: 44),
                            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
                            alignment: Alignment.center,
                            decoration: BoxDecoration(
                              color: r.$2.contains(voc.me) ? c.soft : c.panel,
                              borderRadius: look.rCtl,
                              border: Border.all(color: r.$2.contains(voc.me) ? c.accentText : c.line),
                            ),
                            child: Text('${r.$1} ${r.$2.length}', style: TextStyle(color: c.text, fontSize: F.small)),
                          ),
                        ),
                      ),
                  ].map((w) => IntrinsicWidth(child: w)).toList()),
                ),
            ]),
          ),
        ],
      ),
    );
  }

  Widget _image(ChatLine l) {
    final look = context.look, c = look.c;
    final im = l.image!;
    final maxW = (MediaQuery.sizeOf(context).width * 0.62).clamp(120.0, 420.0);
    final aspect = (im.width > 0 && im.height > 0) ? im.width / im.height : 4 / 3;
    final h = (maxW / aspect).clamp(60.0, 380.0);
    if (im.state == 'failed') {
      return Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
        child: Text([t('image_failed'), im.error].whereType<String>().join('\n'), style: TextStyle(color: c.badText, fontSize: F.small)),
      );
    }
    final bytes = (im.state == 'ready' || l.mine) && l.key != null ? voc.imageOf(l.key!) : null;
    if (bytes == null) {
      final p = im.total == 0 ? 0.0 : im.got / im.total;
      return SizedBox(
        width: maxW,
        height: h,
        child: Center(
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            SizedBox.square(dimension: 28, child: CircularProgressIndicator(strokeWidth: 3, value: p > 0 ? p : null)),
            const SizedBox(height: 8),
            Text(t('receiving'), style: TextStyle(color: c.dim, fontSize: F.small)),
          ]),
        ),
      );
    }
    return Semantics(
      image: true,
      label: t('photo'),
      child: GestureDetector(
        onTap: () => Navigator.of(context).push(MaterialPageRoute(builder: (_) => _ImageView(bytes: bytes))),
        child: Stack(children: [
          ClipRRect(
            borderRadius: look.rCtl,
            child: Image.memory(
              bytes,
              width: maxW,
              height: h,
              fit: BoxFit.cover,
              cacheWidth: 900,
              gaplessPlayback: true,
              // 手机不认识的格式：说清楚，不留一块空白
              errorBuilder: (_, _, _) => Container(width: maxW, height: h, color: c.soft, alignment: Alignment.center, child: Text(t('image_failed'), style: TextStyle(color: c.badText, fontSize: F.small))),
            ),
          ),
          if (im.state == 'sending')
            Positioned(
              right: 6,
              bottom: 6,
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
                decoration: BoxDecoration(color: const Color(0xB3101114), borderRadius: look.rCtl),
                child: Text(t('sending_pct', {'p': im.total == 0 ? 0 : (im.got * 100 ~/ im.total)}), style: const TextStyle(fontSize: F.tab, color: Colors.white)),
              ),
            ),
        ]),
      ),
    );
  }

  Widget _poll(ChatLine l) {
    final look = context.look, c = look.c;
    final p = l.poll!;
    final mine = p.votes[voc.me] ?? const <int>[];
    final voters = p.votes.length;
    // 选项有自己的底色，在哪种气泡上都看得出是能点的；得票的部分用强调色染一层
    final fill = Color.alphaBlend(c.accent.withValues(alpha: c.dark ? 0.3 : 0.16), c.panel);
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Row(children: [
        Ic(VocIcons.poll, size: 20, color: c.accentText),
        const SizedBox(width: 8),
        Expanded(child: Text(p.question, style: TextStyle(color: c.text, fontSize: F.body, fontWeight: FontWeight.w700, height: 1.35))),
      ]),
      const SizedBox(height: 8),
      for (var i = 0; i < p.options.length; i++)
        Padding(
          padding: const EdgeInsets.only(bottom: 6),
          child: Semantics(
            button: !p.closed,
            checked: mine.contains(i),
            child: InkWell(
              borderRadius: look.rCtl,
              onTap: p.closed || l.key == null
                  ? null
                  : () => _do('vote', {
                        'key': l.key,
                        'choices': mine.contains(i) ? mine.where((x) => p.multi && x != i).toList() : [if (p.multi) ...mine, i],
                      }),
              child: Container(
                clipBehavior: Clip.antiAlias,
                decoration: BoxDecoration(color: c.panel, borderRadius: look.rCtl, border: Border.all(color: mine.contains(i) ? c.accentText : c.line)),
                child: Stack(children: [
                  Positioned.fill(child: FractionallySizedBox(alignment: Alignment.centerLeft, widthFactor: voters == 0 ? 0 : p.count(i) / voters, child: ColoredBox(color: fill))),
                  Container(
                    constraints: const BoxConstraints(minHeight: 40),
                    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                    child: Row(children: [
                      Expanded(child: Text(p.options[i], style: TextStyle(color: c.text, fontSize: F.body, height: 1.3))),
                      if (mine.contains(i)) Padding(padding: const EdgeInsets.only(left: 8), child: Ic(VocIcons.check, size: 18, color: c.accentText)),
                      const SizedBox(width: 8),
                      Text('${p.count(i)}', style: TextStyle(color: c.text, fontSize: F.small)),
                    ]),
                  ),
                ]),
              ),
            ),
          ),
        ),
      Text(t(p.closed ? 'poll_closed' : 'poll_votes', {'n': voters}), style: TextStyle(color: c.dim, fontSize: F.small)),
    ]);
  }
}

/// 一条消息在引用、预览里写成一句话
abstract final class MessagesText {
  static String of(ChatLine l) => l.isImage ? '[${t('photo')}]' : (l.poll?.question ?? l.text.replaceAll('\n', ' '));
}

/// 断线时聊天页顶上也提示
class LostStrip extends VocView {
  const LostStrip({super.key});

  @override
  Widget build(BuildContext context) => voc.lost ? Strip(icon: VocIcons.wifi, kind: StripKind.warn, busy: true, text: t('reconnecting')) : const SizedBox.shrink();
}

class _NewPoll extends StatefulWidget {
  const _NewPoll();

  @override
  State<_NewPoll> createState() => _NewPollState();
}

class _NewPollState extends State<_NewPoll> {
  final _q = TextEditingController();
  final _opts = [TextEditingController(), TextEditingController()];
  bool _multi = false;

  @override
  void dispose() {
    _q.dispose();
    for (final o in _opts) {
      o.dispose();
    }
    super.dispose();
  }

  List<String> get _filled => _opts.map((o) => o.text.trim()).where((o) => o.isNotEmpty).toList();

  @override
  Widget build(BuildContext context) => AlertDialog(
        title: Text(t('new_poll')),
        content: SizedBox(
          width: 420,
          child: SingleChildScrollView(
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              TextField(controller: _q, maxLength: 200, onChanged: (_) => setState(() {}), decoration: InputDecoration(hintText: t('poll_question'), counterText: '')),
              const SizedBox(height: 12),
              for (var i = 0; i < _opts.length; i++)
                Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: TextField(controller: _opts[i], maxLength: 60, onChanged: (_) => setState(() {}), decoration: InputDecoration(hintText: t('poll_option', {'n': i + 1}), counterText: '')),
                ),
              if (_opts.length < 10)
                Align(
                  alignment: Alignment.centerLeft,
                  child: TextButton.icon(onPressed: () => setState(() => _opts.add(TextEditingController())), icon: Ic(VocIcons.plus, size: 20, color: context.c.accentText), label: Text(t('add_option'))),
                ),
              MergeSemantics(
                child: Row(children: [Expanded(child: Text(t('multi_choice'))), Switch(value: _multi, onChanged: (v) => setState(() => _multi = v))]),
              ),
            ]),
          ),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context), child: Text(t('cancel'))),
          FilledButton(onPressed: _q.text.trim().isEmpty || _filled.length < 2 ? null : () => Navigator.pop(context, (_q.text.trim(), _filled, _multi)), child: Text(t('start_poll'))),
        ],
      );
}

/// 点开图片：全屏、双指缩放
class _ImageView extends StatelessWidget {
  const _ImageView({required this.bytes});
  final Uint8List bytes;

  @override
  Widget build(BuildContext context) => AnnotatedRegion<SystemUiOverlayStyle>(
        value: SystemUiOverlayStyle.light.copyWith(statusBarColor: Colors.transparent, systemNavigationBarColor: Colors.black),
        child: Scaffold(
          backgroundColor: Colors.black,
          // expand：不然整块只有返回按钮那么大，图片缩成左上角一小块
          body: Stack(fit: StackFit.expand, children: [
            InteractiveViewer(
              maxScale: 6,
              child: Image.memory(bytes, fit: BoxFit.contain, errorBuilder: (_, _, _) => Center(child: Text(t('image_failed'), style: const TextStyle(color: Colors.white, fontSize: F.body)))),
            ),
            Align(
              alignment: Alignment.topLeft,
              child: SafeArea(
                child: Padding(
                  padding: const EdgeInsets.all(8),
                  // 图片可能是白的：底下垫一块深色，返回按钮才看得见
                  child: Material(color: const Color(0xB3101114), shape: const CircleBorder(), child: IcButton(VocIcons.back, tip: t('back'), color: Colors.white, onTap: () => Navigator.of(context).maybePop())),
                ),
              ),
            ),
          ]),
        ),
      );
}
