// VOC 手机版（第 100 项）：Flutter 界面，语音 / 加密 / 网络都在 Rust 的 voc-core 里。
// 第 110 项起：8 套主题（look.dart、themes.dart），底部「频道 / 消息 / 我」，进频道后是单独的房间页。
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'home.dart';
import 'login.dart';
import 'look.dart';
import 'native.dart';
import 'strings.dart';

final voc = Voc();
final navKey = GlobalKey<NavigatorState>();

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge);
  await voc.start(langCode(lang));
  lang = langOf(voc.savedLang); // 用户在设置里选过的语言优先，没选过跟系统
  FlutterError.onError = logUiError;
  runApp(const VocApp());
}

/// 界面画不出来的错写进日志（设置 → 复制诊断日志）。同一个错每次重画都会再来一遍，只记一次；
/// 只记错误的第一行和出在哪，不带聊天内容
void logUiError(FlutterErrorDetails d) {
  FlutterError.presentError(d);
  final where = '${d.stack}'.split('\n').where((l) => l.contains('package:voc/')).take(3).map((l) => l.replaceFirst(RegExp(r'^#\d+\s+'), ''));
  final line = '${d.exception}'.split('\n').first;
  final text = '界面出错：${line.length > 200 ? line.substring(0, 200) : line} ← ${where.join(' ← ')}';
  if (_logged.length < 30 && _logged.add(text)) voc.cmdRaw({'op': 'log', 'text': text}, poll: false);
}

final _logged = <String>{};

class VocApp extends StatefulWidget {
  const VocApp({super.key});

  @override
  State<VocApp> createState() => _VocAppState();
}

class _VocAppState extends State<VocApp> {
  bool _inside = voc.inside;

  @override
  void initState() {
    super.initState();
    voc.addListener(_changed);
  }

  @override
  void dispose() {
    voc.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    // 退出登录、重连不上了：房间、聊天这些页面都收起来，回到登录页
    if (_inside && !voc.inside) navKey.currentState?.popUntil((r) => r.isFirst);
    _inside = voc.inside;
    setState(() {});
  }

  // 主题没变就用同一份（状态一秒变好几次，不用每次重算）
  int? _id;
  late ThemeData _light, _dark;

  @override
  Widget build(BuildContext context) {
    if (_id != voc.theme) {
      _id = voc.theme;
      _light = Look.of(voc.theme, 1, Brightness.light).data;
      _dark = Look.of(voc.theme, 2, Brightness.dark).data;
    }
    return MaterialApp(
      title: 'VOC',
      navigatorKey: navKey,
      debugShowCheckedModeBanner: false,
      theme: _light,
      darkTheme: _dark,
      themeMode: switch (voc.mode) { 1 => ThemeMode.light, 2 => ThemeMode.dark, _ => ThemeMode.system },
      themeAnimationStyle: AnimationStyle.noAnimation,
      // 系统字体放得很大时，超过 1.8 倍按 1.8 倍排（再大按钮上的字就放不下了）
      builder: (_, child) => MediaQuery.withClampedTextScaling(maxScaleFactor: 1.8, child: child!),
      home: voc.inside ? const HomePage() : const LoginPage(),
    );
  }
}
