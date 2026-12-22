// 登录页（第 110 项）：上次的服务器一点就进；新服务器粘贴邀请码；没有邀请码再手动填
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'icons.dart';
import 'look.dart';
import 'main.dart';
import 'strings.dart';
import 'widgets.dart';

class LoginPage extends StatefulWidget {
  const LoginPage({super.key});

  @override
  State<LoginPage> createState() => _LoginPageState();
}

class _LoginPageState extends State<LoginPage> {
  late final _name = TextEditingController(text: voc.savedName);
  late final _server = TextEditingController(text: voc.hasCode ? '' : voc.savedServer);
  final _invite = TextEditingController(), _code = TextEditingController();
  final _nameFocus = FocusNode();
  bool _manual = false;
  String? _localError;
  bool _asked = false;

  /// 正在用哪种方式登录：同一个授权码在别处在线时，用同样的内容再来一次
  Map<String, dynamic>? _last;

  @override
  void initState() {
    super.initState();
    voc.addListener(_changed);
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    voc.removeListener(_changed);
    for (final c in [_name, _server, _invite, _code]) {
      c.dispose();
    }
    _nameFocus.dispose();
    super.dispose();
  }

  void _login(Map<String, dynamic> what, {bool takeover = false}) {
    FocusScope.of(context).unfocus();
    _last = what;
    final e = voc.cmd('login', {...what, 'takeover': takeover});
    setState(() {
      _localError = e;
      _asked = false;
    });
  }

  bool _needName() {
    if (_name.text.trim().isNotEmpty) return false;
    setState(() => _localError = t('need_name'));
    _nameFocus.requestFocus();
    return true;
  }

  void _join() {
    final text = _invite.text.trim();
    if (text.isEmpty) return;
    final r = voc.cmdRaw({'op': 'parse_invite', 'text': text});
    if (r['ok'] != true || !text.contains('VOC1:')) {
      setState(() => _localError = t('not_invite'));
      return;
    }
    if (_needName()) return;
    _login({'server': r['server'] ?? text, 'name': _name.text, 'code': r['code'] ?? ''});
  }

  Future<void> _paste() async {
    final d = await Clipboard.getData('text/plain');
    if (d?.text == null || !mounted) return;
    setState(() {
      _invite.text = d!.text!.trim();
      _localError = null;
    });
  }

  @override
  Widget build(BuildContext context) {
    final look = context.look, c = look.c;
    final busy = voc.screen == 'connecting';
    final err = _localError ?? voc.error ?? voc.saveError;
    final ao = voc.alreadyOnline;
    if (ao != null && !_asked && !busy) {
      _asked = true;
      WidgetsBinding.instance.addPostFrameCallback((_) => _askTakeover(ao[0] as String));
    }
    final saved = voc.hasCode && voc.savedServer.isNotEmpty && voc.savedName.isNotEmpty;
    return AnnotatedRegion<SystemUiOverlayStyle>(
      value: look.overlay.copyWith(systemNavigationBarColor: c.bg),
      child: Scaffold(
        backgroundColor: c.bg,
        body: SafeArea(
          child: Center(
            child: SingleChildScrollView(
              padding: const EdgeInsets.symmetric(horizontal: 22, vertical: 24),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 440),
                child: busy ? _connecting(context) : _form(context, saved, err),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _brand(BuildContext context) => Row(mainAxisAlignment: MainAxisAlignment.center, children: [
        const VocLogo(size: 52),
        const SizedBox(width: 14),
        Text('VOC', style: TextStyle(color: context.c.text, fontSize: 30, fontWeight: FontWeight.w800, letterSpacing: 1.5)),
      ]);

  Widget _connecting(BuildContext context) {
    final c = context.c;
    final server = _last?['server'] as String? ?? voc.savedServer;
    return Column(mainAxisSize: MainAxisSize.min, children: [
      _brand(context),
      const SizedBox(height: 40),
      const SizedBox.square(dimension: 30, child: CircularProgressIndicator(strokeWidth: 3)),
      const SizedBox(height: 18),
      Semantics(liveRegion: true, child: Text(t('connecting_to', {'x': server}), textAlign: TextAlign.center, style: TextStyle(color: c.dim, fontSize: F.body))),
      const SizedBox(height: 18),
      TextButton(onPressed: () => voc.cmd('logout'), child: Text(t('cancel'))),
    ]);
  }

  Widget _form(BuildContext context, bool saved, String? err) {
    final look = context.look, c = look.c;
    Widget head(String text) => Semantics(header: true, child: Text(text, style: TextStyle(color: c.text, fontSize: F.h2, fontWeight: FontWeight.w700, height: 1.35)));
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
      _brand(context),
      const SizedBox(height: 28),
      if (err != null) Semantics(liveRegion: true, child: Strip(icon: VocIcons.warn, kind: StripKind.bad, text: err, margin: const EdgeInsets.only(bottom: 20))),
      if (saved) ...[
        head(t('last_server')),
        const SizedBox(height: 10),
        Container(
          padding: const EdgeInsets.fromLTRB(14, 12, 12, 12),
          decoration: look.card(),
          child: LayoutBuilder(builder: (context, box) {
            final down = tight(context, box.maxWidth);
            final enter = FilledButton(onPressed: () => _login({'server': voc.savedServer, 'name': voc.savedName, 'code': ''}), child: Text(t('enter')));
            final who = Row(children: [
              Container(
                width: 42,
                height: 42,
                alignment: Alignment.center,
                decoration: BoxDecoration(color: c.accent, borderRadius: look.rCtl),
                child: ExcludeSemantics(child: Text(serverLetter(voc.savedServer), textScaler: TextScaler.noScaling, style: TextStyle(color: c.on, fontSize: 19, fontWeight: FontWeight.w700))),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text(voc.savedServer, maxLines: down ? 3 : 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: c.text, fontSize: F.body, fontWeight: FontWeight.w600, height: 1.35)),
                  Text(voc.savedName, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: c.faint, fontSize: F.small, height: 1.35)),
                ]),
              ),
              if (!down) ...[const SizedBox(width: 10), enter],
            ]);
            return down ? Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [who, const SizedBox(height: 12), enter]) : who;
          }),
        ),
        const SizedBox(height: 32),
      ],
      head(t('join_new')),
      const SizedBox(height: 4),
      Text(t('join_new_desc'), style: TextStyle(color: c.faint, fontSize: F.small, height: 1.45)),
      const SizedBox(height: 14),
      TextField(controller: _name, focusNode: _nameFocus, maxLength: 32, textInputAction: TextInputAction.next, decoration: InputDecoration(labelText: t('name'), counterText: '')),
      const SizedBox(height: 12),
      if (!_manual)
        Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Expanded(
            child: TextField(
              controller: _invite,
              autocorrect: false,
              enableSuggestions: false,
              onChanged: (_) => setState(() => _localError = null),
              onSubmitted: (_) => _join(),
              decoration: InputDecoration(hintText: t('paste_invite'), hintMaxLines: 1, suffixIcon: IcButton(VocIcons.copy, tip: t('paste_invite'), size: 20, onTap: _paste)),
            ),
          ),
          const SizedBox(width: 10),
          FilledButton(style: FilledButton.styleFrom(minimumSize: const Size(72, 48)), onPressed: _invite.text.trim().isEmpty ? null : _join, child: Text(t('join'))),
        ])
      else ...[
        TextField(controller: _server, autocorrect: false, enableSuggestions: false, keyboardType: TextInputType.url, textInputAction: TextInputAction.next, decoration: InputDecoration(labelText: t('server'), hintText: t('server_hint'))),
        const SizedBox(height: 12),
        TextField(
          controller: _code,
          obscureText: true,
          autocorrect: false,
          enableSuggestions: false,
          onSubmitted: (_) => _manualLogin(),
          decoration: InputDecoration(labelText: t('code'), helperText: voc.hasCode && _server.text.trim() == voc.savedServer ? t('code_saved') : null, helperMaxLines: 2),
        ),
        const SizedBox(height: 14),
        FilledButton(style: FilledButton.styleFrom(minimumSize: const Size(72, 48)), onPressed: _manualLogin, child: Text(t('join'))),
      ],
      const SizedBox(height: 6),
      TextButton(
        style: TextButton.styleFrom(textStyle: context.btn(F.small, FontWeight.w600)),
        onPressed: () => setState(() {
          _manual = !_manual;
          _localError = null;
        }),
        child: Text(t(_manual ? 'paste_invite' : 'manual'), textAlign: TextAlign.center),
      ),
      const SizedBox(height: 26),
      Row(mainAxisAlignment: MainAxisAlignment.center, children: [
        Ic(VocIcons.shield, size: 18, color: c.faint),
        const SizedBox(width: 8),
        Flexible(child: Text(t('e2e'), style: TextStyle(color: c.faint, fontSize: F.small))),
      ]),
    ]);
  }

  void _manualLogin() {
    if (_needName()) return;
    _login({'server': _server.text, 'name': _name.text, 'code': _code.text});
  }

  Future<void> _askTakeover(String device) async {
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(t('already_online_title')),
        content: Text(t('already_online_body', {'dev': device})),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: Text(t('cancel'))),
          FilledButton(onPressed: () => Navigator.pop(context, true), child: Text(t('take_over'))),
        ],
      ),
    );
    if (yes == true) _login(_last ?? {'server': voc.savedServer, 'name': voc.savedName, 'code': ''}, takeover: true);
  }
}
