// 聊天页：频道聊天（peer == null）或私聊。消息端到端加密，关掉 VOC 就清空（和电脑版一样不存盘）。
import 'package:material_ui/material_ui.dart';

import 'main.dart';
import 'native.dart';
import 'strings.dart';
import 'widgets.dart';

class ChatPage extends StatefulWidget {
  const ChatPage({super.key, required this.peer, required this.title});
  final int? peer;
  final String title;

  @override
  State<ChatPage> createState() => _ChatPageState();
}

class _ChatPageState extends State<ChatPage> {
  final _input = TextEditingController();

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

  void _send() {
    final text = _input.text.trim();
    if (text.isEmpty) return;
    final e = widget.peer == null ? voc.cmd('chat', {'text': text}) : voc.cmd('dm', {'to': widget.peer, 'text': text});
    if (e != null) {
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(e)));
      return;
    }
    _input.clear();
  }

  String _time(int ms) {
    final d = DateTime.fromMillisecondsSinceEpoch(ms);
    return '${d.hour.toString().padLeft(2, '0')}:${d.minute.toString().padLeft(2, '0')}';
  }

  @override
  Widget build(BuildContext context) {
    final lines = _lines.reversed.toList();
    return Scaffold(
      appBar: AppBar(
        backgroundColor: VocColors.bg,
        title: Row(children: [
          if (widget.peer != null) ...[Avatar(name: widget.title, id: widget.peer!, size: 28), const SizedBox(width: 10)],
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
        SafeArea(
          top: false,
          child: Container(
            color: VocColors.panel,
            padding: const EdgeInsets.fromLTRB(10, 8, 6, 8),
            child: Row(children: [
              Expanded(
                child: TextField(
                  controller: _input,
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

  Widget _bubble(ChatLine l) {
    if (l.system) {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 6),
        child: Center(child: Text(l.text, textAlign: TextAlign.center, style: const TextStyle(color: VocColors.dim, fontSize: 12))),
      );
    }
    final bubble = Container(
      constraints: BoxConstraints(maxWidth: MediaQuery.of(context).size.width * 0.75),
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      decoration: BoxDecoration(
        color: l.mine ? VocColors.accent.withValues(alpha: 0.28) : VocColors.card,
        borderRadius: BorderRadius.circular(14),
      ),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        if (!l.mine && widget.peer == null) Text(l.from, style: const TextStyle(color: VocColors.teal, fontSize: 12, fontWeight: FontWeight.w600)),
        SelectableText(l.text),
        const SizedBox(height: 2),
        Text('${_time(l.ts)}${l.edited ? ' ${t('edited')}' : ''}', style: const TextStyle(color: VocColors.dim, fontSize: 10)),
      ]),
    );
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 3),
      child: Row(
        mainAxisAlignment: l.mine ? MainAxisAlignment.end : MainAxisAlignment.start,
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          if (!l.mine) ...[Avatar(name: l.from, id: l.fromId, size: 26), const SizedBox(width: 6)],
          bubble,
        ],
      ),
    );
  }
}
