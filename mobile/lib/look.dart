// 主题（第 110 项）：颜色和形状在 themes.dart（从电脑版生成），这里把它变成 Flutter 的 ThemeData，界面用 context.look 取。
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'themes.dart';

/// 全部字号就这五种（第 110-C-3 条）
abstract final class F {
  static const h1 = 21.0, h2 = 17.0, body = 15.0, small = 13.0, tab = 12.0;
}

class Look extends ThemeExtension<Look> {
  const Look(this.theme, this.c);

  /// id：第几套主题；mode：0 跟系统 / 1 浅色 / 2 深色
  factory Look.of(int id, int mode, Brightness system) {
    final t = vocThemes[id >= 0 && id < vocThemes.length ? id : defaultTheme];
    final dark = mode == 2 || (mode == 0 && system == Brightness.dark);
    return Look(t, dark ? t.dark : t.light);
  }

  final VocTheme theme;
  final Pal c;

  BorderRadius get rCard => BorderRadius.circular(theme.rCard);
  BorderRadius get rBtn => BorderRadius.circular(theme.rBtn);
  BorderRadius get rCtl => BorderRadius.circular(theme.rCtl);

  /// 页面最底下的颜色：浮起的主题，几块面板之间露出来的就是它
  Color get page => theme.float ? c.page : c.bg;

  /// 几块面板之间的缝
  double get gap => theme.float ? 8 : 0;

  bool get lined => theme.card == CardStyle.outline || theme.card == CardStyle.groove;

  /// 卡片的底（按主题：投影 / 纯色 / 细线 / 凹槽）
  BoxDecoration card({Color? fill, BorderRadius? radius}) => BoxDecoration(
        color: fill ?? c.panel,
        borderRadius: radius ?? rCard,
        border: lined ? Border.all(color: c.line) : null,
        boxShadow: theme.card == CardStyle.shadow ? [BoxShadow(color: Color(c.dark ? 0x40000000 : 0x14102A1E), blurRadius: 4, offset: const Offset(0, 1))] : null,
      );

  BorderRadius avaRadius(double size) => BorderRadius.circular(theme.avaPx > 0 ? (theme.avaPx < size / 4 ? theme.avaPx : size / 4) : size * theme.avaRadius);

  /// 自选的名字颜色（第 98-79 项）
  Color? nameColor(int? i) => i == null || i < 0 ? null : (c.dark ? nameColorsDark : nameColorsLight)[i % 12];

  /// 状态栏、底部导航条上的图标是深是浅：跟着顶栏、底栏的底色走
  SystemUiOverlayStyle get overlay {
    Brightness on(Color bg) => bg.computeLuminance() > 0.4 ? Brightness.dark : Brightness.light;
    return SystemUiOverlayStyle(
      statusBarColor: Colors.transparent,
      statusBarIconBrightness: on(c.side),
      statusBarBrightness: on(c.side) == Brightness.dark ? Brightness.light : Brightness.dark, // iPhone 的说法相反
      systemNavigationBarColor: c.panel,
      systemNavigationBarIconBrightness: on(c.panel),
      systemNavigationBarDividerColor: Colors.transparent,
    );
  }

  ThemeData get data {
    final b = c.dark ? Brightness.dark : Brightness.light;
    final side = lined ? BorderSide(color: c.line) : BorderSide.none;
    RoundedRectangleBorder shape(double r, [BorderSide s = BorderSide.none]) => RoundedRectangleBorder(borderRadius: BorderRadius.circular(r), side: s);
    OutlineInputBorder field(BorderSide s) => OutlineInputBorder(borderRadius: rCtl, borderSide: s);
    final base = ThemeData(brightness: b, useMaterial3: true);
    // 只换字号、粗细，字体还是系统自己的
    TextStyle st(double size, [FontWeight w = FontWeight.w400]) => base.textTheme.bodyMedium!.copyWith(fontSize: size, fontWeight: w, height: 1.35, letterSpacing: 0);
    final bold = st(F.body, FontWeight.w600);
    return base.copyWith(
      extensions: [this],
      colorScheme: ColorScheme(
        brightness: b,
        primary: c.accent,
        onPrimary: c.on,
        primaryContainer: c.soft,
        onPrimaryContainer: c.accentText,
        secondary: c.accent,
        onSecondary: c.on,
        secondaryContainer: c.soft,
        onSecondaryContainer: c.accentText,
        tertiary: c.speak,
        onTertiary: c.bg,
        error: c.bad,
        onError: Colors.white,
        errorContainer: c.badSoft,
        onErrorContainer: c.badText,
        surface: c.bg,
        onSurface: c.text,
        onSurfaceVariant: c.dim,
        surfaceContainerLowest: c.bg,
        surfaceContainerLow: c.panel,
        surfaceContainer: c.panel,
        surfaceContainerHigh: c.panel,
        surfaceContainerHighest: c.raised,
        surfaceTint: Colors.transparent,
        outline: c.faint,
        outlineVariant: c.line,
        inverseSurface: c.text,
        onInverseSurface: c.bg,
        inversePrimary: c.soft,
        shadow: Colors.black,
        scrim: Colors.black,
      ),
      scaffoldBackgroundColor: page,
      canvasColor: c.panel,
      dividerColor: c.line,
      splashColor: c.hover.withValues(alpha: 0.7),
      highlightColor: c.hover.withValues(alpha: 0.5),
      textTheme: base.textTheme
          .copyWith(
            bodyLarge: st(F.body),
            bodyMedium: st(F.body),
            bodySmall: st(F.small),
            titleLarge: st(F.h1, FontWeight.w700),
            titleMedium: st(F.h2, FontWeight.w600),
            titleSmall: bold,
            labelLarge: bold,
            labelMedium: st(F.small),
            labelSmall: st(F.tab),
          )
          .apply(bodyColor: c.text, displayColor: c.text),
      textSelectionTheme: TextSelectionThemeData(cursorColor: c.accentText, selectionColor: c.sel, selectionHandleColor: c.accentText),
      inputDecorationTheme: InputDecorationTheme(
        filled: true,
        fillColor: lined ? c.panel : c.raised,
        hintStyle: TextStyle(color: c.faint, fontSize: F.body),
        labelStyle: TextStyle(color: c.dim),
        floatingLabelStyle: TextStyle(color: c.accentText),
        helperStyle: TextStyle(color: c.faint, fontSize: F.small),
        border: field(side),
        enabledBorder: field(side),
        disabledBorder: field(side),
        focusedBorder: field(BorderSide(color: c.accentText, width: 1.5)),
        contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 13),
      ),
      filledButtonTheme: FilledButtonThemeData(
        style: FilledButton.styleFrom(
          backgroundColor: c.accent,
          foregroundColor: c.on,
          disabledBackgroundColor: c.raised,
          disabledForegroundColor: c.faint,
          minimumSize: const Size(64, 44),
          padding: const EdgeInsets.symmetric(horizontal: 18),
          textStyle: bold,
          shape: shape(theme.rBtn),
        ),
      ),
      textButtonTheme: TextButtonThemeData(
        style: TextButton.styleFrom(foregroundColor: c.accentText, minimumSize: const Size(44, 44), padding: const EdgeInsets.symmetric(horizontal: 12), textStyle: bold, shape: shape(theme.rBtn)),
      ),
      iconButtonTheme: IconButtonThemeData(style: IconButton.styleFrom(foregroundColor: c.dim, minimumSize: const Size.square(44), shape: shape(theme.rBtn))),
      switchTheme: SwitchThemeData(
        thumbColor: WidgetStateProperty.resolveWith((s) => s.contains(WidgetState.selected) ? c.on : c.faint),
        trackColor: WidgetStateProperty.resolveWith((s) => s.contains(WidgetState.selected) ? c.accent : c.raised),
        trackOutlineColor: WidgetStateProperty.resolveWith((s) => s.contains(WidgetState.selected) ? c.accent : c.faint),
        trackOutlineWidth: const WidgetStatePropertyAll(1.5),
      ),
      sliderTheme: SliderThemeData(
        activeTrackColor: c.accent,
        inactiveTrackColor: c.raised == c.panel ? c.line : c.raised,
        thumbColor: c.accent,
        overlayColor: c.accent.withValues(alpha: 0.12),
        trackHeight: 6,
      ),
      progressIndicatorTheme: ProgressIndicatorThemeData(color: c.accentText),
      dialogTheme: DialogThemeData(
        backgroundColor: c.panel,
        shape: shape(theme.rCard + 2, side),
        titleTextStyle: st(F.h2, FontWeight.w600).copyWith(color: c.text),
        contentTextStyle: st(F.body).copyWith(color: c.text, height: 1.4),
      ),
      bottomSheetTheme: BottomSheetThemeData(
        backgroundColor: c.panel,
        modalBackgroundColor: c.panel,
        dragHandleColor: c.faint,
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.vertical(top: Radius.circular(theme.rCard + 6)), side: side),
      ),
      snackBarTheme: SnackBarThemeData(
        behavior: SnackBarBehavior.floating,
        backgroundColor: c.text,
        contentTextStyle: st(F.body).copyWith(color: c.bg),
        shape: shape(theme.rCtl),
      ),
      tooltipTheme: TooltipThemeData(
        decoration: BoxDecoration(color: c.text, borderRadius: rCtl),
        textStyle: st(F.small).copyWith(color: c.bg),
      ),
      listTileTheme: ListTileThemeData(
        textColor: c.text,
        iconColor: c.dim,
        titleTextStyle: st(F.body).copyWith(color: c.text),
        subtitleTextStyle: st(F.small).copyWith(color: c.faint),
      ),
    );
  }

  @override
  Look copyWith() => this;

  @override
  Look lerp(covariant Look? other, double t) => t < 0.5 || other == null ? this : other;
}

extension LookOf on BuildContext {
  /// 按钮上的字：从主题里来，字体才和别处一样（直接写 TextStyle 会丢掉字体名）
  TextStyle btn(double size, FontWeight w) => Theme.of(this).textTheme.labelLarge!.copyWith(fontSize: size, fontWeight: w);
  Look get look => Theme.of(this).extension<Look>()!;
  Pal get c => look.c;
}

/// 名字 → 稳定的头像底色（voc_core::avatar::name_hue，同一条规则）：不在线、已经走了的人用；在线的用引擎分好的
int nameHue(List<int> utf8Name) => utf8Name.fold(5381, (h, b) => ((h * 33) & 0xFFFFFFFF) ^ b) % 8;

/// 头像上写哪个字（voc_core::avatar::avatar_letter，同一条规则）：
/// 中日韩名字写最后一个字（小明、小鱼、小林分得清，后面的数字不算），英文写第一个字母
String avatarLetter(String name) {
  bool cjk(int c) => (c >= 0x3040 && c <= 0x30FF) || (c >= 0x3400 && c <= 0x4DBF) || (c >= 0x4E00 && c <= 0x9FFF) || (c >= 0xAC00 && c <= 0xD7AF) || (c >= 0xF900 && c <= 0xFAFF);
  final last = name.runes.where(cjk).lastOrNull;
  if (last != null) return String.fromCharCode(last);
  final word = RegExp(r'[\p{L}\p{N}]', unicode: true).firstMatch(name);
  if (word != null) return word.group(0)!.toUpperCase();
  // 只有表情或符号的名字：写第一个看得见的
  final any = name.trim();
  return any.isEmpty ? '?' : any.characters.first;
}

/// 服务器图标上的字：名字的第一个字
String serverLetter(String name) => name.trim().isEmpty ? 'V' : name.trim().characters.first.toUpperCase();
