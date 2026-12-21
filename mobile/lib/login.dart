// 登录页：服务器地址（或邀请码）、昵称、授权码
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'main.dart';
import 'strings.dart';
import 'widgets.dart';

class LoginPage extends StatefulWidget {
  const LoginPage({super.key});

  @override
  State<LoginPage> createState() => _LoginPageState();
}

class _LoginPageState extends State<LoginPage> {
  late final _server = TextEditingController(text: voc.savedServer);
  late final _name = TextEditingController(text: voc.savedName);
  final _code = TextEditingController();
  String? _localError;
  String? _note;
  bool _asked = false;

  // 连接中 / 出错 / 同码在别处在线：状态一变就重画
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
    _server.dispose();
    _name.dispose();
    _code.dispose();
    super.dispose();
  }

  void _login({bool takeover = false}) {
    FocusScope.of(context).unfocus();
    final e = voc.cmd('login', {'server': _server.text, 'name': _name.text, 'code': _code.text, 'takeover': takeover});
    setState(() {
      _localError = e;
      _asked = false;
    });
  }

  /// 服务器地址框里贴了邀请码：拆开填好
  void _maybeInvite(String text) {
    if (!text.contains('VOC1:')) return;
    final r = voc.cmdRaw({'op': 'parse_invite', 'text': text});
    if (r['ok'] == true) {
      setState(() {
        _server.text = r['server'] as String;
        _code.text = r['code'] as String;
        _note = t('invite_filled');
      });
    }
  }

  Future<void> _pasteInvite() async {
    final d = await Clipboard.getData('text/plain');
    if (d?.text != null) _maybeInvite(d!.text!);
  }

  @override
  Widget build(BuildContext context) {
    final busy = voc.screen == 'connecting' || voc.screen == 'reconnecting';
    final err = _localError ?? voc.error ?? voc.saveError;
    final ao = voc.alreadyOnline;
    if (ao != null && !_asked) {
      _asked = true;
      WidgetsBinding.instance.addPostFrameCallback((_) => _askTakeover(ao[0] as String));
    }
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.symmetric(horizontal: 28, vertical: 24),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 420),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  const Center(child: VocLogo(size: 76)),
                  const SizedBox(height: 14),
                  const Center(child: Text('VOC', style: TextStyle(fontSize: 34, fontWeight: FontWeight.w700, letterSpacing: 2))),
                  const SizedBox(height: 4),
                  Center(child: Text(t('tagline'), style: const TextStyle(color: VocColors.dim))),
                  const SizedBox(height: 32),
                  TextField(
                    controller: _server,
                    enabled: !busy,
                    decoration: InputDecoration(
                      labelText: t('server'),
                      hintText: t('server_hint'),
                      suffixIcon: IconButton(tooltip: t('paste_invite'), icon: const Icon(Icons.content_paste_rounded), onPressed: busy ? null : _pasteInvite),
                    ),
                    keyboardType: TextInputType.url,
                    autocorrect: false,
                    onChanged: _maybeInvite,
                  ),
                  const SizedBox(height: 12),
                  TextField(controller: _name, enabled: !busy, decoration: InputDecoration(labelText: t('name')), maxLength: 32),
                  const SizedBox(height: 4),
                  TextField(
                    controller: _code,
                    enabled: !busy,
                    obscureText: true,
                    autocorrect: false,
                    decoration: InputDecoration(labelText: t('code'), helperText: voc.hasCode ? t('code_saved') : null),
                  ),
                  if (_note != null) ...[const SizedBox(height: 10), Text(_note!, style: const TextStyle(color: VocColors.teal))],
                  if (err != null && !busy) ...[const SizedBox(height: 12), Text(err, style: const TextStyle(color: VocColors.danger))],
                  const SizedBox(height: 24),
                  FilledButton(
                    style: FilledButton.styleFrom(padding: const EdgeInsets.symmetric(vertical: 16), shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12))),
                    onPressed: busy ? null : _login,
                    child: busy
                        ? Row(mainAxisAlignment: MainAxisAlignment.center, children: [
                            const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2)),
                            const SizedBox(width: 12),
                            Text(voc.screen == 'reconnecting' ? t('reconnecting') : t('connecting')),
                          ])
                        : Text(t('sign_in'), style: const TextStyle(fontSize: 16)),
                  ),
                  if (voc.screen == 'reconnecting' && voc.reconnectReason.isNotEmpty) ...[
                    const SizedBox(height: 10),
                    Text(voc.reconnectReason, style: const TextStyle(color: VocColors.dim, fontSize: 12)),
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Future<void> _askTakeover(String device) async {
    final yes = await showDialog<bool>(
      context: context,
      builder: (c) => AlertDialog(
        title: Text(t('already_online_title')),
        content: Text(t('already_online_body', {'dev': device})),
        actions: [
          TextButton(onPressed: () => Navigator.pop(c, false), child: Text(t('cancel'))),
          FilledButton(onPressed: () => Navigator.pop(c, true), child: Text(t('take_over'))),
        ],
      ),
    );
    if (yes == true) _login(takeover: true);
  }
}
