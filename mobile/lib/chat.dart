// 聊天页：频道聊天（peer == null）或私聊。消息端到端加密，关掉 VOC 就清空（和电脑版一样不存盘）。
// 第 104 项起：长按消息 → 表情回应 / 回复 / 复制 / 编辑 / 撤回 / 结束投票；发图片、发起投票；名字颜色、称号、头像。
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'main.dart';
import 'native.dart';
import 'strings.dart';
import 'widgets.dart';

/// 能用的表情回应（和电脑版一样）
const reactionEmojis = ['👍', '😂', '❤', '😮', '😢', '👎'];

class ChatPage extends StatefulWidget {
  const ChatPage({super.key, required this.peer, required this.title});
  final int? peer;
  final String title;

  @override
  State<ChatPage> createState() => _ChatPageState();
}

class _ChatPageState extends State<ChatPage> {
  final _input = TextEditingController();
  final _focus = FocusNode();

  /// 正在回复 / 正在编辑的那条
  ChatLine? _replyTo, _editing;
  bool _picking = false;

  @override
  void initState() {
    super.initState();
    voc.addListener(_changed);
    if (widget.peer != null) voc.cmd('read_dm', {'peer': widget.peer});
  }

  @override
  void dispose() {
    voc.removeListener(_changed);
    _input.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _changed() {
    if (!mounted) return;
    if (voc.screen != 'main') {
      Navigator.of(context).maybePop();
      return;
    }
    if (widget.peer != null && voc.dms.any((d) => d.peer == widget.peer && d.unread > 0)) voc.cmd('read_dm', {'peer': widget.peer});
    setState(() {});
  }

  List<ChatLine> get _lines {
    if (widget.peer == null) return voc.chat;
    return voc.dms.where((d) => d.peer == widget.peer).firstOrNull?.lines ?? [];
  }

  Map<String, dynamic> get _to => widget.peer == null ? {} : {'to': widget.peer};

  void _snack(String text) => ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));

  void _send() {
    final text = _input.text.trim();
    if (text.isEmpty) return;
    String? e;
    if (_editing != null) {
      e = voc.cmd('edit', {'key': _editing!.key, 'text': text, ..._to});
    } else {
      final reply = _replyTo?.key;
      e = widget.peer == null ? voc.cmd('chat', {'text': text, 'reply': reply}) : voc.cmd('dm', {'to': widget.peer, 'text': text, 'reply': reply});
    }
    if (e != null) {
      _snack(e);
      return;
    }
    _input.clear();
    setState(() => _replyTo = _editing = null);
  }

  Future<void> _sendImage() async {
    if (_picking) return;
    _picking = true;
    try {
      final path = await voc.pickImage();
      if (path == null) return;
      final e = voc.cmd('send_image', {'path': path, ..._to});
      if (e != null) _snack(e);
    } catch (e) {
      _snack('$e');
    } finally {
      _picking = false;
    }
  }

  Future<void> _newPoll() async {
    final q = TextEditingController();
    final opts = [TextEditingController(), TextEditingController()];
    var multi = false;
    final ok = await showDialog<bool>(
      context: context,
      builder: (c) => StatefulBuilder(builder: (c, set) {
        return AlertDialog(
          title: Text(t('new_poll')),
          content: SingleChildScrollView(
            child: Column(mainAxisSize: MainAxisSize.min, children: [
              TextField(controller: q, maxLength: 200, decoration: InputDecoration(hintText: t('poll_question'))),
              for (var i = 0; i < opts.length; i++)
                TextField(controller: opts[i], maxLength: 60, decoration: InputDecoration(hintText: t('poll_option', {'n': i + 1}))),
              if (opts.length < 10)
                Align(
                  alignment: Alignment.centerLeft,
                  child: TextButton.icon(onPressed: () => set(() => opts.add(TextEditingController())), icon: const Icon(Icons.add_rounded), label: Text(t('add_option'))),
                ),
              SwitchListTile(contentPadding: EdgeInsets.zero, title: Text(t('multi_choice')), value: multi, onChanged: (v) => set(() => multi = v)),
            ]),
          ),
          actions: [
            TextButton(onPressed: () => Navigator.pop(c, false), child: Text(t('cancel'))),
            FilledButton(onPressed: () => Navigator.pop(c, true), child: Text(t('start_poll'))),
          ],
        );
      }),
    );
    if (ok != true) return;
    final options = opts.map((o) => o.text.trim()).where((o) => o.isNotEmpty).toList();
    final e = voc.cmd('poll', {'question': q.text.trim(), 'options': options, 'multi': multi, ..._to});
    if (e != null) _snack(e);
  }

  void _menu(ChatLine l) {
    final canAct = l.key != null && !l.system;
    showModalBottomSheet(
      context: context,
      backgroundColor: VocColors.panel,
      showDragHandle: true,
      builder: (c) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          if (canAct)
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12),
              child: Row(mainAxisAlignment: MainAxisAlignment.spaceEvenly, children: [
                for (final emo in reactionEmojis)
                  IconButton(
                    iconSize: 28,
                    onPressed: () {
                      Navigator.pop(c);
                      final mine = l.reactions.any((r) => r.$1 == emo && r.$2.contains(voc.me));
                      final e = voc.cmd('react', {'key': l.key, 'emoji': emo, 'on': !mine, ..._to});
                      if (e != null) _snack(e);
                    },
                    icon: Text(emo, style: const TextStyle(fontSize: 26)),
                  ),
              ]),
            ),
          if (canAct)
            ListTile(
              leading: const Icon(Icons.reply_rounded),
              title: Text(t('reply')),
              onTap: () {
                Navigator.pop(c);
                setState(() {
                  _editing = null;
                  _replyTo = l;
                });
                _focus.requestFocus();
              },
            ),
          if (!l.isImage)
            ListTile(
              leading: const Icon(Icons.copy_rounded),
              title: Text(t('copy')),
              onTap: () {
                Navigator.pop(c);
                Clipboard.setData(ClipboardData(text: l.text));
                _snack(t('copied'));
              },
            ),
          if (canAct && l.mine && !l.isImage && l.poll == null)
            ListTile(
              leading: const Icon(Icons.edit_rounded),
              title: Text(t('edit')),
              onTap: () {
                Navigator.pop(c);
                setState(() {
                  _replyTo = null;
                  _editing = l;
                  _input.text = l.text;
                });
                _focus.requestFocus();
              },
            ),
          if (canAct && l.mine && l.poll != null && !l.poll!.closed)
            ListTile(
              leading: const Icon(Icons.lock_rounded),
              title: Text(t('close_poll')),
              onTap: () {
                Navigator.pop(c);
                final e = voc.cmd('close_poll', {'key': l.key, ..._to});
                if (e != null) _snack(e);
              },
            ),
          if (canAct && l.mine)
            ListTile(
              leading: const Icon(Icons.undo_rounded, color: VocColors.danger),
              title: Text(t('unsend'), style: const TextStyle(color: VocColors.danger)),
              onTap: () {
                Navigator.pop(c);
                final e = voc.cmd('recall', {'key': l.key, ..._to});
                if (e != null) _snack(e);
              },
            ),
        ]),
      ),
    );
  }

  String _time(int ms) {
    final d = DateTime.fromMillisecondsSinceEpoch(ms);
    return '${d.hour.toString().padLeft(2, '0')}:${d.minute.toString().padLeft(2, '0')}';
  }

  @override
  Widget build(BuildContext context) {
    final lines = _lines.reversed.toList();
    final peer = widget.peer == null ? null : voc.users.where((u) => u.id == widget.peer).firstOrNull;
    final banner = _editing != null
        ? (t('editing'), _editing!.text)
        : _replyTo != null
            ? (t('replying_to', {'x': _replyTo!.from}), _replyTo!.isImage ? t('photo') : _replyTo!.text)
            : null;
    return Scaffold(
      appBar: AppBar(
        backgroundColor: VocColors.bg,
        title: Row(children: [
          if (widget.peer != null) ...[
            Avatar(name: widget.title, id: widget.peer!, size: 28, image: peer == null ? null : voc.avatarOf(peer), status: peer?.status),
            const SizedBox(width: 10),
          ],
          Expanded(child: Text(widget.title, overflow: TextOverflow.ellipsis)),
        ]),
      ),
      body: Column(children: [
        Expanded(
          child: ListView.builder(
            reverse: true,
            padding: const EdgeInsets.fromLTRB(12, 8, 12, 8),
            itemCount: lines.length,
            itemBuilder: (_, i) => _bubble(lines[i]),
          ),
        ),
        if (banner != null)
          Container(
            color: VocColors.card,
            padding: const EdgeInsets.fromLTRB(14, 6, 4, 6),
            child: Row(children: [
              Icon(_editing != null ? Icons.edit_rounded : Icons.reply_rounded, size: 18, color: VocColors.accent),
              const SizedBox(width: 8),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text(banner.$1, style: const TextStyle(color: VocColors.accent, fontSize: 12)),
                  Text(banner.$2, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(color: VocColors.dim, fontSize: 12)),
                ]),
              ),
              IconButton(
                icon: const Icon(Icons.close_rounded, size: 18),
                onPressed: () => setState(() {
                  if (_editing != null) _input.clear();
                  _replyTo = _editing = null;
                }),
              ),
            ]),
          ),
        SafeArea(
          top: false,
          child: Container(
            color: VocColors.panel,
            padding: const EdgeInsets.fromLTRB(4, 8, 6, 8),
            child: Row(children: [
              IconButton(tooltip: t('photo'), icon: const Icon(Icons.image_outlined), onPressed: _editing == null ? _sendImage : null),
              IconButton(tooltip: t('new_poll'), icon: const Icon(Icons.poll_outlined), onPressed: _editing == null ? _newPoll : null),
              Expanded(
                child: TextField(
                  controller: _input,
                  focusNode: _focus,
                  minLines: 1,
                  maxLines: 5,
                  textInputAction: TextInputAction.send,
                  onSubmitted: (_) => _send(),
                  decoration: InputDecoration(hintText: t('message_hint'), isDense: true),
                ),
              ),
              IconButton(tooltip: t('send'), icon: const Icon(Icons.send_rounded, color: VocColors.accent), onPressed: _send),
            ]),
          ),
        ),
      ]),
    );
  }

  Widget _image(ChatLine l) {
    final im = l.image!;
    final maxW = MediaQuery.of(context).size.width * 0.6;
    final aspect = (im.width > 0 && im.height > 0) ? im.width / im.height : 4 / 3;
    final w = maxW, h = (maxW / aspect).clamp(60.0, 360.0);
    if (im.state == 'failed') {
      return Text('${t('image_failed')}${im.error == null ? '' : '：${im.error}'}', style: const TextStyle(color: VocColors.danger, fontSize: 12));
    }
    final bytes = (im.state == 'ready' || l.mine) && l.key != null ? voc.imageOf(l.key!) : null;
    if (bytes == null) {
      final p = im.total == 0 ? 0.0 : im.got / im.total;
      return SizedBox(
        width: w,
        height: h,
        child: Center(
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            CircularProgressIndicator(value: p > 0 ? p : null),
            const SizedBox(height: 8),
            Text(t('receiving'), style: const TextStyle(color: VocColors.dim, fontSize: 12)),
          ]),
        ),
      );
    }
    return GestureDetector(
      onTap: () => Navigator.of(context).push(MaterialPageRoute(builder: (_) => _ImageView(bytes: bytes))),
      child: Stack(children: [
        ClipRRect(
          borderRadius: BorderRadius.circular(10),
          child: Image.memory(bytes, width: w, height: h, fit: BoxFit.cover, cacheWidth: 900, gaplessPlayback: true),
        ),
        if (im.state == 'sending')
          Positioned(
            right: 6,
            bottom: 6,
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
              decoration: BoxDecoration(color: const Color(0x99000000), borderRadius: BorderRadius.circular(8)),
              child: Text(t('sending_pct', {'p': im.total == 0 ? 0 : (im.got * 100 ~/ im.total)}), style: const TextStyle(fontSize: 11, color: Colors.white)),
            ),
          ),
      ]),
    );
  }

  Widget _poll(ChatLine l) {
    final p = l.poll!;
    final mine = p.votes[voc.me] ?? const <int>[];
    final voters = p.votes.length;
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Row(children: [
        const Icon(Icons.poll_rounded, size: 18, color: VocColors.accent),
        const SizedBox(width: 6),
        Expanded(child: Text(p.question, style: const TextStyle(fontWeight: FontWeight.w600))),
      ]),
      const SizedBox(height: 6),
      for (var i = 0; i < p.options.length; i++)
        Padding(
          padding: const EdgeInsets.only(bottom: 4),
          child: InkWell(
            borderRadius: BorderRadius.circular(8),
            onTap: p.closed || l.key == null
                ? null
                : () {
                    List<int> next;
                    if (p.multi) {
                      next = mine.contains(i) ? mine.where((x) => x != i).toList() : [...mine, i];
                    } else {
                      next = mine.contains(i) ? <int>[] : [i];
                    }
                    final e = voc.cmd('vote', {'key': l.key, 'choices': next, ..._to});
                    if (e != null) _snack(e);
                  },
            child: Stack(children: [
              Positioned.fill(
                child: FractionallySizedBox(
                  alignment: Alignment.centerLeft,
                  widthFactor: voters == 0 ? 0 : p.count(i) / voters,
                  child: Container(decoration: BoxDecoration(color: VocColors.accent.withValues(alpha: 0.25), borderRadius: BorderRadius.circular(8))),
                ),
              ),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
                child: Row(children: [
                  Icon(
                    mine.contains(i) ? (p.multi ? Icons.check_box_rounded : Icons.radio_button_checked_rounded) : (p.multi ? Icons.check_box_outline_blank_rounded : Icons.radio_button_off_rounded),
                    size: 18,
                    color: VocColors.accent,
                  ),
                  const SizedBox(width: 8),
                  Expanded(child: Text(p.options[i])),
                  Text('${p.count(i)}', style: const TextStyle(color: VocColors.dim, fontSize: 12)),
                ]),
              ),
            ]),
          ),
        ),
      Text(p.closed ? t('poll_closed', {'n': voters}) : t('poll_votes', {'n': voters}), style: const TextStyle(color: VocColors.dim, fontSize: 11)),
    ]);
  }

  Widget _bubble(ChatLine l) {
    if (l.system) {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 6),
        child: Center(child: Text(l.text, textAlign: TextAlign.center, style: const TextStyle(color: VocColors.dim, fontSize: 12))),
      );
    }
    final who = voc.users.where((u) => u.id == l.fromId).firstOrNull;
    final color = nameColor(who?.color) ?? VocColors.teal;
    final bubble = GestureDetector(
      onLongPress: () => _menu(l),
      child: Container(
        constraints: BoxConstraints(maxWidth: MediaQuery.of(context).size.width * 0.75),
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
        decoration: BoxDecoration(
          color: l.mine ? VocColors.accent.withValues(alpha: 0.28) : VocColors.card,
          borderRadius: BorderRadius.circular(14),
        ),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          if (!l.mine && widget.peer == null)
            Text.rich(TextSpan(children: [
              TextSpan(text: l.from, style: TextStyle(color: color, fontSize: 12, fontWeight: FontWeight.w600)),
              if (who?.title != null && who!.title!.isNotEmpty) TextSpan(text: '  ${who.title}', style: const TextStyle(color: VocColors.dim, fontSize: 11)),
            ])),
          if (l.replyName != null)
            Container(
              margin: const EdgeInsets.only(top: 2, bottom: 4),
              padding: const EdgeInsets.fromLTRB(8, 4, 8, 4),
              decoration: const BoxDecoration(border: Border(left: BorderSide(color: VocColors.accent, width: 3))),
              child: Text('${l.replyName}：${l.replyText ?? ''}', maxLines: 2, overflow: TextOverflow.ellipsis, style: const TextStyle(color: VocColors.dim, fontSize: 12)),
            ),
          if (l.isImage && l.image != null)
            _image(l)
          else if (l.poll != null)
            _poll(l)
          else
            Text(l.text),
          if (l.reactions.isNotEmpty) ...[
            const SizedBox(height: 4),
            Wrap(spacing: 4, runSpacing: 4, children: [
              for (final r in l.reactions)
                GestureDetector(
                  onTap: l.key == null ? null : () => voc.cmd('react', {'key': l.key, 'emoji': r.$1, 'on': !r.$2.contains(voc.me), ..._to}),
                  child: Container(
                    padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
                    decoration: BoxDecoration(
                      color: r.$2.contains(voc.me) ? VocColors.accent.withValues(alpha: 0.35) : VocColors.line,
                      borderRadius: BorderRadius.circular(10),
                    ),
                    child: Text('${r.$1} ${r.$2.length}', style: const TextStyle(fontSize: 12)),
                  ),
                ),
            ]),
          ],
          const SizedBox(height: 2),
          Text('${_time(l.ts)}${l.edited ? ' ${t('edited')}' : ''}', style: const TextStyle(color: VocColors.dim, fontSize: 10)),
        ]),
      ),
    );
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 3),
      child: Row(
        mainAxisAlignment: l.mine ? MainAxisAlignment.end : MainAxisAlignment.start,
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          if (!l.mine) ...[Avatar(name: l.from, id: l.fromId, size: 26, image: who == null ? null : voc.avatarOf(who)), const SizedBox(width: 6)],
          bubble,
        ],
      ),
    );
  }
}

/// 点开图片：全屏、双指缩放
class _ImageView extends StatelessWidget {
  const _ImageView({required this.bytes});
  final Uint8List bytes;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: Colors.black,
      appBar: AppBar(backgroundColor: Colors.black, foregroundColor: Colors.white),
      body: InteractiveViewer(maxScale: 6, child: Center(child: Image.memory(bytes, fit: BoxFit.contain))),
    );
  }
}
