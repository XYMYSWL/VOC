// VOC 手机版（第 100 项）：Flutter 界面，语音 / 加密 / 网络都在 Rust 的 voc-core 里。
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'home.dart';
import 'login.dart';
import 'native.dart';
import 'strings.dart';

final voc = Voc();

/// VOC 的颜色（和电脑版、应用图标「声纹 V」一样）
class VocColors {
  static const bg = Color(0xFF0F121B);
  static const panel = Color(0xFF171C28);
  static const card = Color(0xFF1D2436);
  static const line = Color(0xFF2A3247);
  static const text = Color(0xFFE8EBF4);
  static const dim = Color(0xFF9AA3B8);
  static const accent = Color(0xFF6F7BFF);
  static const teal = Color(0xFF3BE0C8);
  static const violet = Color(0xFFC06BFF);
  static const danger = Color(0xFFF0616D);
}

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  SystemChrome.setSystemUIOverlayStyle(const SystemUiOverlayStyle(statusBarColor: Colors.transparent));
  await voc.start(langCode(lang));
  lang = langOf(voc.savedLang); // 用户在设置里选过的语言优先，没选过跟系统
  runApp(const VocApp());
}

class VocApp extends StatefulWidget {
  const VocApp({super.key});

  @override
  State<VocApp> createState() => _VocAppState();
}

class _VocAppState extends State<VocApp> {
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

  void _changed() => setState(() {});

  @override
  Widget build(BuildContext context) {
    final scheme = ColorScheme.fromSeed(seedColor: VocColors.accent, brightness: Brightness.dark).copyWith(
      surface: VocColors.bg,
      primary: VocColors.accent,
      secondary: VocColors.teal,
      error: VocColors.danger,
    );
    return MaterialApp(
      title: 'VOC',
      debugShowCheckedModeBanner: false,
      theme: ThemeData(
        colorScheme: scheme,
        scaffoldBackgroundColor: VocColors.bg,
        useMaterial3: true,
        inputDecorationTheme: InputDecorationTheme(
          filled: true,
          fillColor: VocColors.card,
          border: OutlineInputBorder(borderRadius: BorderRadius.circular(12), borderSide: BorderSide.none),
          contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 14),
        ),
      ),
      home: switch (voc.screen) {
        'main' => const HomePage(),
        _ => const LoginPage(),
      },
    );
  }
}
