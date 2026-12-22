#!/usr/bin/env python3
"""从电脑版的源码生成手机版的主题颜色和图标数据，两边不会走样。

    python mobile/tool/gen_look.py

读 crates/voc-client/src/theme/palettes.rs 和 crates/voc-client/src/icons.rs，
写 mobile/lib/themes.dart 和 mobile/lib/icon_data.dart。改了颜色或图标后跑一次。
"""
import math
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parents[2]
CLIENT = ROOT / "crates/voc-client/src"
LIB = ROOT / "mobile/lib"
HEAD = "// 由 mobile/tool/gen_look.py 从电脑版的 {src} 生成，不要手改。\n"


def camel(s):
    a = s.split("_")
    return a[0] + "".join(x.capitalize() for x in a[1:])


# ---------------------------------------------------------------- 主题

def themes():
    src = (CLIENT / "theme/palettes.rs").read_text(encoding="utf-8")
    pals = {}
    for name, body in re.findall(r"static (\w+): Palette = Palette \{(.*?)\n\};", src, re.S):
        p = {k: v.upper() for k, v in re.findall(r"(\w+): c\(0x([0-9A-Fa-f]{6})\)", body)}
        p["ava"] = [x.upper() for x in re.findall(r"0x([0-9A-Fa-f]{6})", re.search(r"ava: \[(.*?)\]", body, re.S).group(1))]
        pals[name] = p
    fields = re.findall(r"pub (\w+): Color32,", src.split("pub struct Palette {")[1].split("\n}")[0])
    out = [HEAD.format(src="crates/voc-client/src/theme/palettes.rs"), "import 'dart:ui';\n\n"]
    out.append("/// 一套颜色（每个主题浅色、深色各一套）。字段的意思见 palettes.rs 的 Palette\nclass Pal {\n  const Pal({\n    required this.dark,\n")
    out += [f"    required this.{camel(f)},\n" for f in fields]
    out.append("    required this.ava,\n  });\n  final bool dark;\n")
    out += [f"  final Color {camel(f)};\n" for f in fields]
    out.append("  final List<Color> ava;\n}\n\n")
    out.append("""/// 卡片：很淡的投影 / 只有底色 / 细线 / 细线 + 顶上一道亮边
enum CardStyle { shadow, fill, outline, groove }

/// 说话的人怎么突出（手机上：头像外一圈、再加一层淡晕、头像反色、名牌变强调色）
enum SpeakStyle { ring, halo, invert, flood, plate, vu }

/// 图标：线条 / 双色 / 实心
enum IconStyle { line, duo, solid }

class VocTheme {
  const VocTheme(this.name, this.light, this.dark, {required this.card, required this.rCard, required this.rBtn, required this.rCtl, required this.avaRadius, required this.avaPx, required this.speak, required this.icon, this.float = false});

  /// 名字：中文、English、日本語
  final List<String> name;
  final Pal light, dark;
  final CardStyle card;
  final double rCard, rBtn, rCtl;

  /// 头像圆角：占边长的比例（0.5 = 圆）；avaPx > 0 时是固定圆角
  final double avaRadius, avaPx;
  final SpeakStyle speak;
  final IconStyle icon;

  /// 几块面板分开浮着，中间露出底色
  final bool float;
}

""")
    default = int(re.search(r"pub const DEFAULT: u8 = (\d+);", src).group(1))
    out.append(f"/// 默认主题（黑白）\nconst defaultTheme = {default};\n\n")
    # 三种语言的名字
    names = {}
    for line in (ROOT / "crates/voc-i18n/strings/voc.tsv").read_text(encoding="utf-8").splitlines():
        c = line.split("\t")
        if len(c) >= 3:
            names[c[0]] = c[:3]
    out.append("const vocThemes = <VocTheme>[\n")
    rows = re.findall(r"Theme \{ name: tn!\(\"(.*?)\"\).*?shape: (.*?), light: &(\w+), dark: &(\w+) \}", src)
    assert len(rows) == 8, len(rows)
    for zh, sh, lt, dk in rows:
        m = re.search(r"shape\(Card::(\w+), \[(\d+), (\d+), (\d+)\], Ava::(\w+)(?:\(([\d.]+)\))?, Speak::(\w+), (\w+)\)", sh)
        card, a, b, c, ava, val, speak, icon = m.groups()
        frac = {"Circle": "0.5", "Soft": val, "Px": "0"}[ava]
        px = val if ava == "Px" else "0"
        tail = ", float: true" if "float: true" in sh else ""
        nm = ", ".join("'" + n + "'" for n in names[zh])
        out.append(f"  VocTheme([{nm}], _{camel(lt.lower())}, _{camel(dk.lower())}, card: CardStyle.{card.lower()}, rCard: {a}, rBtn: {b}, rCtl: {c}, avaRadius: {frac}, avaPx: {px}, speak: SpeakStyle.{speak.lower()}, icon: IconStyle.{icon.lower()}{tail}),\n")
    out.append("];\n")
    for name, p in pals.items():
        out.append(f"\nconst _{camel(name.lower())} = Pal(\n  dark: {'true' if name.endswith('DARK') else 'false'},\n")
        out += [f"  {camel(f)}: Color(0xFF{p[f]}),\n" for f in fields]
        out.append("  ava: [" + ", ".join(f"Color(0xFF{x})" for x in p["ava"]) + "],\n);\n")
    # 名字颜色
    th = (CLIENT / "theme.rs").read_text(encoding="utf-8")
    fn = th.split("pub fn chosen_name_color(")[1].split("\n}")[0]
    for tag, zh in (("DARK", "深色"), ("LIGHT", "浅色")):
        cs = re.findall(r"0x([0-9A-Fa-f]{6})", fn.split(f"const {tag}:")[1].split("];")[0])
        assert len(cs) == 12
        out.append(f"\n/// 名字颜色（第 98-79 项），{zh}主题用\nconst nameColors{tag.capitalize()} = <Color>[" + ", ".join(f"Color(0xFF{c.upper()})" for c in cs) + "];\n")
    (LIB / "themes.dart").write_text("".join(out), encoding="utf-8", newline="\n")
    return len(rows), len(fields)


# ---------------------------------------------------------------- 图标

ARGS = {"M": 2, "L": 2, "H": 1, "V": 1, "C": 6, "S": 4, "Q": 4, "T": 2, "A": 7, "Z": 0}


def tokens(d):
    """按 SVG 的写法拆开：圆弧的两个标志位可以和后面的数连着写"""
    i, cmd, out = 0, None, []
    num = re.compile(r"[\s,]*([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)")
    flag = re.compile(r"[\s,]*([01])")
    while True:
        while i < len(d) and d[i] in " ,\n":
            i += 1
        if i >= len(d):
            return out
        if d[i].isalpha():
            cmd = d[i]
            i += 1
            if cmd in "Zz":
                out.append(("Z", []))
                continue
        a = []
        for k in range(ARGS[cmd.upper()]):
            m = (flag if cmd.upper() == "A" and k in (3, 4) else num).match(d, i)
            a.append(float(m.group(1)))
            i = m.end()
        out.append((cmd, a))
        if cmd == "M":
            cmd = "L"
        elif cmd == "m":
            cmd = "l"


def arc(x0, y0, rx, ry, phi, large, sweep, x, y):
    """圆弧换成三次贝塞尔（SVG 1.1 附录 F.6）"""
    if rx == 0 or ry == 0 or (x0 == x and y0 == y):
        return [(x0, y0, x, y, x, y)]
    rx, ry, ph = abs(rx), abs(ry), math.radians(phi)
    c, s = math.cos(ph), math.sin(ph)
    dx, dy = (x0 - x) / 2, (y0 - y) / 2
    x1, y1 = c * dx + s * dy, -s * dx + c * dy
    k = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry)
    if k > 1:
        rx, ry = rx * math.sqrt(k), ry * math.sqrt(k)
    n = max(0.0, rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1)
    f = math.sqrt(n / (rx * rx * y1 * y1 + ry * ry * x1 * x1)) * (-1 if large == sweep else 1)
    cx1, cy1 = f * rx * y1 / ry, -f * ry * x1 / rx
    cx, cy = c * cx1 - s * cy1 + (x0 + x) / 2, s * cx1 + c * cy1 + (y0 + y) / 2
    t1 = math.atan2((y1 - cy1) / ry, (x1 - cx1) / rx)
    t2 = math.atan2((-y1 - cy1) / ry, (-x1 - cx1) / rx)
    dt = t2 - t1
    if sweep and dt < 0:
        dt += 2 * math.pi
    if not sweep and dt > 0:
        dt -= 2 * math.pi
    seg = max(1, math.ceil(abs(dt) / (math.pi / 2) - 1e-9))
    h = dt / seg
    al = 4 / 3 * math.tan(h / 4)

    def pt(t):
        return cx + rx * math.cos(t) * c - ry * math.sin(t) * s, cy + rx * math.cos(t) * s + ry * math.sin(t) * c

    def d(t):
        return -rx * math.sin(t) * c - ry * math.cos(t) * s, -rx * math.sin(t) * s + ry * math.cos(t) * c

    res = []
    for i in range(seg):
        a, b = t1 + i * h, t1 + (i + 1) * h
        (ax, ay), (bx, by), (dax, day), (dbx, dby) = pt(a), pt(b), d(a), d(b)
        res.append((ax + al * dax, ay + al * day, bx - al * dbx, by - al * dby, bx, by))
    return res


def absolute(d):
    """只留绝对坐标的 M / L / C / Z，Dart 那边一个小循环就能读"""
    x = y = sx = sy = 0.0
    px = py = None  # 上一条曲线的第二个控制点（S 用）
    out = []
    f = lambda v: ("%.3f" % v).rstrip("0").rstrip(".").replace("-0", "0") if abs(v) < 5e-4 else ("%.3f" % v).rstrip("0").rstrip(".")
    for cmd, a in tokens(d):
        up, rel = cmd.upper(), cmd.islower()
        ox, oy = (x, y) if rel else (0.0, 0.0)
        prev, px, py = (px, py), None, None
        if up == "Z":
            out.append("Z")
            x, y = sx, sy
        elif up in "ML":
            x, y = a[0] + ox, a[1] + oy
            if up == "M":
                sx, sy = x, y
            out.append(f"{up} {f(x)} {f(y)}")
        elif up == "H":
            x = a[0] + ox
            out.append(f"L {f(x)} {f(y)}")
        elif up == "V":
            y = a[0] + oy
            out.append(f"L {f(x)} {f(y)}")
        elif up in "CS":
            if up == "S":
                c1 = (2 * x - prev[0], 2 * y - prev[1]) if prev[0] is not None else (x, y)
                a = [c1[0] - ox, c1[1] - oy] + a
            c = [v + (ox if i % 2 == 0 else oy) for i, v in enumerate(a)]
            out.append("C " + " ".join(map(f, c)))
            px, py, x, y = c[2], c[3], c[4], c[5]
        elif up == "A":
            ex, ey = a[5] + ox, a[6] + oy
            for c in arc(x, y, a[0], a[1], a[2], int(a[3]), int(a[4]), ex, ey):
                out.append("C " + " ".join(map(f, c)))
            x, y = ex, ey
        else:
            raise ValueError(cmd)
    return " ".join(out)


# 只有手机版用到的图标，画法和 icons.rs 里的一样：外框线、实体面、内部细节
PHONE_ONLY = {
    "send": ("M20.25 3.75 14 20.25 10.5 13.5 3.75 10z",) * 2 + ("M18.25 5.75 10.5 13.5",),
    "flip": ("M4.4 10.5A7.75 7.75 0 0 1 18.5 7.9 M18.9 4.25V8.25H14.9 M19.6 13.5A7.75 7.75 0 0 1 5.5 16.1 M5.1 19.75V15.75H9.1", "", ""),
    "rotate": (
        "M5 11.5h14a1.5 1.5 0 0 1 1.5 1.5v5.5A1.5 1.5 0 0 1 19 20H5a1.5 1.5 0 0 1-1.5-1.5V13A1.5 1.5 0 0 1 5 11.5z M6.5 8A6 6 0 0 1 16.9 6.6 M17.25 3.25V6.75H13.75",
        "M5 11.5h14a1.5 1.5 0 0 1 1.5 1.5v5.5A1.5 1.5 0 0 1 19 20H5a1.5 1.5 0 0 1-1.5-1.5V13A1.5 1.5 0 0 1 5 11.5z",
        "M17.25 14.75v2",
    ),
}


def icons():
    src = (CLIENT / "icons.rs").read_text(encoding="utf-8")
    consts = dict(re.findall(r'const (\w+): &str = "(.*?)";', src))
    body = src.split("fn def_of(i: Icon) -> Def {")[1].split("\n}")[0]
    lit = lambda e: "".join(re.findall(r'"([^"]*)"', e)) if '"' in e else consts[e.strip()]
    out = [HEAD.format(src="crates/voc-client/src/icons.rs"), "// 24×24 网格：o 外框线，f 实体面（奇偶规则），d 内部细节（实心样式里挖空），x = 「关」（带缺口的斜线）\n\nenum VocIcons {\n"]
    rows = []
    for m in re.finditer(r"\n        (\w+) => def\(", body):
        i, depth, part, parts, quote = m.end(), 1, "", [], False
        while depth:
            ch = body[i]
            if ch == '"':
                quote = not quote
            if not quote:
                depth += ch == "("
                depth -= ch == ")"
                if (ch == "," and depth == 1) or depth == 0:
                    parts.append(part.strip())
                    part = ""
                    i += 1
                    continue
            part += ch
            i += 1
        parts = [p for p in parts if p]
        assert len(parts) == 5, (m.group(1), parts)
        o, f, d = (absolute(lit(p)) for p in parts[:3])
        name = m.group(1)[0].lower() + m.group(1)[1:]
        dots = all(".01" in x for x in lit(parts[0]).split("M") if x.strip())
        extra = "".join(f", {k}: true" for k, v in (("x", parts[3] == "true"), ("dots", dots), ("dotted", ".01" in lit(parts[2]))) if v)
        rows.append(f"  {name}('{o}', '{'=' if f and f == o else f}', '{d}'{extra})")
    for name, parts in PHONE_ONLY.items():
        o, f, d = map(absolute, parts)
        rows.append(f"  {name}('{o}', '{'=' if f and f == o else f}', '{d}')")
    out.append(",\n".join(rows) + ";\n\n")
    out.append("""  const VocIcons(this.o, this.f, this.d, {this.x = false, this.dots = false, this.dotted = false});

  /// f == '=' 表示和 o 一样
  final String o, f, d;
  final bool x;

  /// o 全是圆点 / d 里有圆点：点画大一点，小尺寸也看得见
  final bool dots, dotted;
}
""")
    (LIB / "icon_data.dart").write_text("".join(out), encoding="utf-8", newline="\n")
    return len(rows)


if __name__ == "__main__":
    print("themes: %d, colors: %d" % themes())
    print("icons: %d" % icons())
