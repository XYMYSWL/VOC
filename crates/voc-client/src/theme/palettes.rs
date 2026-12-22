//! 8 套主题的颜色和形状（第 110 项）。每套都有浅色和深色；形状（圆角、卡片画法、头像形状、说话提示、图标样式）两种明暗共用。
//! 手机版用同一组颜色：改了以后跑一次 `python mobile/tool/gen_look.py`，重新生成 `mobile/lib/themes.dart`。
//! `contrast` 测试会查文字看不看得清。

use eframe::egui::Color32;
use voc_i18n::tn;

pub struct Palette {
    /// 窗口最底下（浮起的主题，几块面板之间露出来的就是它）
    pub page: Color32,
    /// 左栏自己的一组颜色：墨松、钴蓝的左栏和正文不是一个底
    pub side: Color32,
    pub side_text: Color32,
    pub side_dim: Color32,
    pub side_faint: Color32,
    pub side_sel: Color32,
    pub side_sel_text: Color32,
    pub side_line: Color32,
    pub side_speak: Color32,
    /// 正文区底色、卡片、卡片上的控件、分隔线
    pub bg: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    /// 强调色、强调色底上的字、淡强调底、强调色的字
    pub accent: Color32,
    pub on: Color32,
    pub soft: Color32,
    pub accent_text: Color32,
    /// 正在说话
    pub speak: Color32,
    pub warn: Color32,
    pub bad: Color32,
    /// 红底（离开、未读数），上面写白字
    pub bad_fill: Color32,
    /// 服务器图标
    pub rail_on: Color32,
    pub rail_on_text: Color32,
    /// 分段按钮选中的那一段
    pub seg_on: Color32,
    pub speak_soft: Color32,
    pub plate: Color32,
    pub warn_soft: Color32,
    pub warn_text: Color32,
    pub bad_soft: Color32,
    pub bad_text: Color32,
    pub ok: Color32,
    /// 鼠标放在控件上
    pub hover: Color32,
    /// 选中的文字 / 选项的底：字是正文颜色
    pub sel: Color32,
    /// 没有自定义头像时：8 种底色，上面的字一种颜色
    pub ava: [Color32; 8],
    pub ava_ink: Color32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Card {
    /// 很淡的投影
    Shadow,
    /// 只有底色
    Fill,
    /// 细线
    Outline,
    /// 细线 + 顶上一道亮边（像设备上的凹槽）
    Groove,
}

/// 正在说话的人怎么突出
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Speak {
    /// 头像外一圈
    Ring,
    /// 头像外一圈 + 一层淡晕
    Halo,
    /// 整张卡片描粗边，头像反色
    Invert,
    /// 整张卡片变成强调色
    Flood,
    /// 卡片描边，名牌变成强调色
    Plate,
    /// 一排电平灯
    Vu,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ava {
    Circle,
    /// 圆角占边长的比例
    Soft(f32),
    /// 固定圆角
    Px(f32),
}

pub struct Shape {
    pub card: Card,
    pub r_card: u8,
    pub r_btn: u8,
    pub r_ctl: u8,
    pub ava: Ava,
    pub speak: Speak,
    /// 几块面板分开浮着（中间露出窗口底色）
    pub float: bool,
    /// 左栏选中的那一行左边有一盏小灯
    pub lamp: bool,
    /// 图标默认样式（用户自己选过就用用户的）
    pub icon: crate::icons::Style,
    /// 数字用 Bahnschrift
    pub num: bool,
}

pub struct Theme {
    pub name: &'static str,
    pub blurb: &'static str,
    pub shape: Shape,
    pub light: &'static Palette,
    pub dark: &'static Palette,
}

/// 默认主题：黑白
pub const DEFAULT: u8 = 2;

const fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const fn shape(card: Card, r: [u8; 3], ava: Ava, speak: Speak, icon: crate::icons::Style) -> Shape {
    Shape { card, r_card: r[0], r_btn: r[1], r_ctl: r[2], ava, speak, float: false, lamp: false, icon, num: false }
}

pub static THEMES: [Theme; 8] = {
    use crate::icons::Style::{Duo, Line, Solid};
    [
        Theme { name: tn!("墨松"), blurb: tn!("深松绿的侧栏，干净的白"), shape: shape(Card::Shadow, [12, 9, 8], Ava::Soft(0.32), Speak::Ring, Duo), light: &PINE_LIGHT, dark: &PINE_DARK },
        Theme { name: tn!("雾蓝"), blurb: tn!("浮在淡蓝灰上，没有硬线"), shape: Shape { float: true, ..shape(Card::Fill, [16, 12, 11], Ava::Circle, Speak::Halo, Duo) }, light: &HAZE_LIGHT, dark: &HAZE_DARK },
        Theme { name: tn!("黑白"), blurb: tn!("只有黑、白和细线"), shape: shape(Card::Outline, [10, 8, 7], Ava::Circle, Speak::Invert, Line), light: &INK_LIGHT, dark: &INK_DARK },
        Theme { name: tn!("钴蓝"), blurb: tn!("一整块钴蓝配纯白"), shape: shape(Card::Fill, [14, 10, 9], Ava::Circle, Speak::Flood, Solid), light: &COBALT_LIGHT, dark: &COBALT_DARK },
        Theme { name: tn!("航站"), blurb: tn!("炭灰底、信号黄，方方正正"), shape: Shape { num: true, ..shape(Card::Fill, [4, 4, 3], Ava::Px(4.0), Speak::Plate, Solid) }, light: &WAY_LIGHT, dark: &WAY_DARK },
        Theme { name: tn!("录音棚"), blurb: tn!("暖灰机身，说话亮电平灯"), shape: Shape { lamp: true, ..shape(Card::Groove, [7, 6, 5], Ava::Circle, Speak::Vu, Duo) }, light: &STUDIO_LIGHT, dark: &STUDIO_DARK },
        Theme { name: tn!("梅子"), blurb: tn!("深梅紫配一点粉"), shape: shape(Card::Fill, [18, 14, 12], Ava::Circle, Speak::Ring, Duo), light: &PLUM_LIGHT, dark: &PLUM_DARK },
        Theme { name: tn!("霜灰"), blurb: tn!("中性深灰，一点冰蓝"), shape: Shape { float: true, ..shape(Card::Fill, [14, 11, 10], Ava::Soft(0.34), Speak::Ring, Duo) }, light: &FROST_LIGHT, dark: &FROST_DARK },
    ]
};

static PINE_LIGHT: Palette = Palette {
    page: c(0xF1F5F2), side: c(0x17352B), side_text: c(0xEAF3EE), side_dim: c(0xB3CBBF),
    side_faint: c(0x8FAC9E), side_sel: c(0x27553F), side_sel_text: c(0xFFFFFF), side_line: c(0x24463A), side_speak: c(0x6FE0A8),
    bg: c(0xF1F5F2), panel: c(0xFFFFFF), raised: c(0xE6EDE8), line: c(0xDAE4DD), text: c(0x14241D),
    dim: c(0x47594F), faint: c(0x5F7268), accent: c(0x1A7650), on: c(0xFFFFFF), soft: c(0xDCEFE4),
    accent_text: c(0x14623F), speak: c(0x1D9A64), warn: c(0x8F5F00), bad: c(0xC0352B), bad_fill: c(0xC0352B),
    rail_on: c(0x5CC592), rail_on_text: c(0x06200F), seg_on: c(0xFFFFFF), speak_soft: c(0xC7E6D8), plate: c(0xF9FBF9),
    warn_soft: c(0xECE4D4), warn_text: c(0x895C01), bad_soft: c(0xF7E5E3), bad_text: c(0xA63229), 
    ok: c(0x1B7146), hover: c(0xD7DFDA), sel: c(0xC5DAD0), ava_ink: c(0x1E3A2E),
    ava: [c(0xCFE5D8), c(0xF0DDB9), c(0xD5DDF0), c(0xEBD0C8), c(0xDCD3EA), c(0xCBE3E6), c(0xEACBE0), c(0xDBEACB)],
};
static PINE_DARK: Palette = Palette {
    page: c(0x14211B), side: c(0x0F1C17), side_text: c(0xEAF3EE), side_dim: c(0xB6C9BF),
    side_faint: c(0x8FA69A), side_sel: c(0x1F3A2E), side_sel_text: c(0xFFFFFF), side_line: c(0x1D3026), side_speak: c(0x6FE0A8),
    bg: c(0x16251E), panel: c(0x1E3028), raised: c(0x294036), line: c(0x2A4136), text: c(0xEAF3EE),
    dim: c(0xB6C9BF), faint: c(0x8FA69A), accent: c(0x5CC592), on: c(0x06200F), soft: c(0x1F4433),
    accent_text: c(0x83DDB0), speak: c(0x6FE0A8), warn: c(0xE9B95B), bad: c(0xE5574B), bad_fill: c(0xBF3D33),
    rail_on: c(0x5CC592), rail_on_text: c(0x06200F), seg_on: c(0x485D53), speak_soft: c(0x325C48), plate: c(0x1A2922),
    warn_soft: c(0x414731), warn_text: c(0xE9B95B), bad_soft: c(0x38352D), bad_text: c(0xE79D94), 
    ok: c(0x62D79A), hover: c(0x384E45), sel: c(0x376550), ava_ink: c(0xEAF3EE),
    ava: [c(0x355A48), c(0x5E4E2C), c(0x3B4A66), c(0x653F37), c(0x4F4364), c(0x31565A), c(0x486036), c(0x603656)],
};
static HAZE_LIGHT: Palette = Palette {
    page: c(0xD9E2EA), side: c(0xF2F6F9), side_text: c(0x1B2A39), side_dim: c(0x465768),
    side_faint: c(0x5B6C7D), side_sel: c(0xD6E3EF), side_sel_text: c(0x163A5E), side_line: c(0xE0E8EF), side_speak: c(0x1F8A78),
    bg: c(0xFBFCFD), panel: c(0xEDF2F6), raised: c(0xE0E9F0), line: c(0xE3EAF0), text: c(0x1B2A39),
    dim: c(0x465768), faint: c(0x5B6C7D), accent: c(0x2C5F92), on: c(0xFFFFFF), soft: c(0xD6E3EF),
    accent_text: c(0x24527F), speak: c(0x1F8A78), warn: c(0x8C5C0A), bad: c(0xBF3B44), bad_fill: c(0xBF3B44),
    rail_on: c(0x2C5F92), rail_on_text: c(0xFFFFFF), seg_on: c(0xFFFFFF), speak_soft: c(0xBAD8D7), plate: c(0xE4EBF1),
    warn_soft: c(0xDDD9CE), warn_text: c(0x7B5511), bad_soft: c(0xE7DADF), bad_text: c(0x9E3842), 
    ok: c(0x1C6A47), hover: c(0xD2DCE3), sel: c(0xC3D3E1), ava_ink: c(0x24384B),
    ava: [c(0xC5D9EA), c(0xCFE3DA), c(0xE6D9E8), c(0xF0DCC9), c(0xD3D6EF), c(0xE9D2D2), c(0xDDEACF), c(0xEACFDF)],
};
static HAZE_DARK: Palette = Palette {
    page: c(0x1B232B), side: c(0x252F38), side_text: c(0xEEF3F7), side_dim: c(0xBECAD5),
    side_faint: c(0xA3B2BF), side_sel: c(0x3A4B5B), side_sel_text: c(0xFFFFFF), side_line: c(0x303C47), side_speak: c(0x7FD6C2),
    bg: c(0x28333D), panel: c(0x33404C), raised: c(0x3F4E5B), line: c(0x3A4854), text: c(0xEEF3F7),
    dim: c(0xBECAD5), faint: c(0xA3B2BF), accent: c(0x93BFE6), on: c(0x0E2233), soft: c(0x3A5064),
    accent_text: c(0xB5D6F2), speak: c(0x7FD6C2), warn: c(0xEDBE6E), bad: c(0xF0868C), bad_fill: c(0xBE444C),
    rail_on: c(0x93BFE6), rail_on_text: c(0x0E2233), seg_on: c(0x5B6874), speak_soft: c(0x46666A), plate: c(0x28333D),
    warn_soft: c(0x535552), warn_text: c(0xEDC683), bad_soft: c(0x4C4954), bad_text: c(0xEFC2C7), 
    ok: c(0x77DBA8), hover: c(0x4D5B67), sel: c(0x576E82), ava_ink: c(0xEEF3F7),
    ava: [c(0x4B6681), c(0x476A60), c(0x66547C), c(0x7A5C45), c(0x525A88), c(0x7A4F55), c(0x5B7549), c(0x7B4D73)],
};
static INK_LIGHT: Palette = Palette {
    page: c(0xFFFFFF), side: c(0xFFFFFF), side_text: c(0x0D0D0D), side_dim: c(0x4A4A4A),
    side_faint: c(0x6B6B6B), side_sel: c(0xEFEFEF), side_sel_text: c(0x000000), side_line: c(0xE3E3E3), side_speak: c(0x000000),
    bg: c(0xFFFFFF), panel: c(0xFFFFFF), raised: c(0xF1F1F1), line: c(0xE0E0E0), text: c(0x0D0D0D),
    dim: c(0x4A4A4A), faint: c(0x6B6B6B), accent: c(0x000000), on: c(0xFFFFFF), soft: c(0xEAEAEA),
    accent_text: c(0x000000), speak: c(0x000000), warn: c(0x8A5A00), bad: c(0xC8102E), bad_fill: c(0xC8102E),
    rail_on: c(0x000000), rail_on_text: c(0xFFFFFF), seg_on: c(0xFFFFFF), speak_soft: c(0xBFBFBF), plate: c(0xFFFFFF),
    warn_soft: c(0xEBE3D4), warn_text: c(0x8A5A00), bad_soft: c(0xF8E0E4), bad_text: c(0xB5102B), 
    ok: c(0x1B7547), hover: c(0xE1E1E1), sel: c(0xCACACA), ava_ink: c(0x17181A),
    ava: [c(0xD6E3F3), c(0xF6DFC9), c(0xD5EAD9), c(0xF4D6DF), c(0xE2DAF4), c(0xF3E8BC), c(0xCDE9E9), c(0xE8D9CD)],
};
static INK_DARK: Palette = Palette {
    page: c(0x000000), side: c(0x000000), side_text: c(0xF7F7F7), side_dim: c(0xBDBDBD),
    side_faint: c(0x949494), side_sel: c(0x1F1F1F), side_sel_text: c(0xFFFFFF), side_line: c(0x262626), side_speak: c(0xFFFFFF),
    bg: c(0x000000), panel: c(0x000000), raised: c(0x1C1C1C), line: c(0x2C2C2C), text: c(0xF7F7F7),
    dim: c(0xBDBDBD), faint: c(0x949494), accent: c(0xFFFFFF), on: c(0x000000), soft: c(0x2A2A2A),
    accent_text: c(0xFFFFFF), speak: c(0xFFFFFF), warn: c(0xF0BC5E), bad: c(0xFF5A6B), bad_fill: c(0xCF1E39),
    rail_on: c(0xFFFFFF), rail_on_text: c(0x000000), seg_on: c(0x3F3F3F), speak_soft: c(0x404040), plate: c(0x000000),
    warn_soft: c(0x292010), warn_text: c(0xF0BC5E), bad_soft: c(0x210C0E), bad_text: c(0xFF5A6B), 
    ok: c(0x62D79A), hover: c(0x2E2E2E), sel: c(0x5C5C5C), ava_ink: c(0xF4F4F4),
    ava: [c(0x2D4058), c(0x573D27), c(0x2A4934), c(0x563140), c(0x42375E), c(0x4C451E), c(0x224D50), c(0x4D3A2E)],
};
static COBALT_LIGHT: Palette = Palette {
    page: c(0xFFFFFF), side: c(0x1A43D4), side_text: c(0xFFFFFF), side_dim: c(0xDDE5FF),
    side_faint: c(0xC3D0FF), side_sel: c(0xFFFFFF), side_sel_text: c(0x1233AE), side_line: c(0x3459DF), side_speak: c(0xFFFFFF),
    bg: c(0xFFFFFF), panel: c(0xEFF3FE), raised: c(0xE1E9FD), line: c(0xD9E2FB), text: c(0x0B1846),
    dim: c(0x3B4A7C), faint: c(0x55638F), accent: c(0x1A43D4), on: c(0xFFFFFF), soft: c(0xDCE5FD),
    accent_text: c(0x1638B8), speak: c(0x1A43D4), warn: c(0x8A5600), bad: c(0xCC2444), bad_fill: c(0xCC2444),
    rail_on: c(0xFFFFFF), rail_on_text: c(0x1530A6), seg_on: c(0xFFFFFF), speak_soft: c(0xBAC7F4), plate: c(0xF6F8FE),
    warn_soft: c(0xDED8D3), warn_text: c(0x845304), bad_soft: c(0xEAD8E6), bad_text: c(0xA52244), 
    ok: c(0x196B49), hover: c(0xD2DAF0), sel: c(0xC1CEF6), ava_ink: c(0x12235F),
    ava: [c(0xC9D6FC), c(0xFAD9C4), c(0xCDE9DF), c(0xF7D0DC), c(0xE2D6F8), c(0xF6E5B4), c(0xD8F6C8), c(0xF6C8F6)],
};
static COBALT_DARK: Palette = Palette {
    page: c(0x12172A), side: c(0x1B37B8), side_text: c(0xFFFFFF), side_dim: c(0xD3DCFF),
    side_faint: c(0xB4C2FA), side_sel: c(0xFFFFFF), side_sel_text: c(0x1530A6), side_line: c(0x3450CB), side_speak: c(0xFFFFFF),
    bg: c(0x12172A), panel: c(0x1D243C), raised: c(0x2A3352), line: c(0x2B3454), text: c(0xF0F3FF),
    dim: c(0xBCC6E8), faint: c(0x94A0C9), accent: c(0x86A2FF), on: c(0x0A1545), soft: c(0x28376E),
    accent_text: c(0xA9BDFF), speak: c(0x4766F0), warn: c(0xEDBB62), bad: c(0xF2697F), bad_fill: c(0xCB3252),
    rail_on: c(0xFFFFFF), rail_on_text: c(0x1530A6), seg_on: c(0x4A526E), speak_soft: c(0x283569), plate: c(0x181E34),
    warn_soft: c(0x403E42), warn_text: c(0xEDBB62), bad_soft: c(0x392D45), bad_text: c(0xF192A5), 
    ok: c(0x62D79A), hover: c(0x3A4260), sel: c(0x445282), ava_ink: c(0xF0F3FF),
    ava: [c(0x34488F), c(0x7A4B31), c(0x2F665A), c(0x7C3650), c(0x574585), c(0x6E5A23), c(0x427530), c(0x75337B)],
};
static WAY_LIGHT: Palette = Palette {
    page: c(0xE6E7E9), side: c(0xFFFFFF), side_text: c(0x1C1E21), side_dim: c(0x474C52),
    side_faint: c(0x5D636A), side_sel: c(0xFFC928), side_sel_text: c(0x1C1E21), side_line: c(0xD9DBDE), side_speak: c(0x1C1E21),
    bg: c(0xE6E7E9), panel: c(0xFFFFFF), raised: c(0xDADCDF), line: c(0xCDD0D4), text: c(0x1C1E21),
    dim: c(0x474C52), faint: c(0x5D636A), accent: c(0xFFC928), on: c(0x1C1E21), soft: c(0xFFF0BF),
    accent_text: c(0x6E5200), speak: c(0x1C1E21), warn: c(0x9A4B00), bad: c(0xCB3021), bad_fill: c(0xCB3021),
    rail_on: c(0xFFC928), rail_on_text: c(0x1C1E21), seg_on: c(0xFFFFFF), speak_soft: c(0xC6C7C8), plate: c(0xF4F4F5),
    warn_soft: c(0xEEE0D4), warn_text: c(0x9A4B00), bad_soft: c(0xF8E4E2), bad_text: c(0x972B21), 
    ok: c(0x1C6C44), hover: c(0xCDCFD2), sel: c(0xE0D9C2), ava_ink: c(0x1C1E21),
    ava: [c(0xC9CED4), c(0xD8D0C5), c(0xC3D5D2), c(0xDBCAD0), c(0xCBCFE3), c(0xD2D9BF), c(0xD5C6D9), c(0xC6D9C8)],
};
static WAY_DARK: Palette = Palette {
    page: c(0x2C2F34), side: c(0x25282C), side_text: c(0xF8F8F6), side_dim: c(0xD0D3D7),
    side_faint: c(0xABB0B7), side_sel: c(0xFFCB2E), side_sel_text: c(0x1C1E21), side_line: c(0x3A3E44), side_speak: c(0xFFCB2E),
    bg: c(0x2F3237), panel: c(0x3B3F46), raised: c(0x4A4F57), line: c(0x4A4F57), text: c(0xF8F8F6),
    dim: c(0xD0D3D7), faint: c(0xABB0B7), accent: c(0xFFCB2E), on: c(0x1C1E21), soft: c(0x544A2B),
    accent_text: c(0xFFD75E), speak: c(0xFFCB2E), warn: c(0xFFB36B), bad: c(0xFF7462), bad_fill: c(0xC6392B),
    rail_on: c(0xFFCB2E), rail_on_text: c(0x1C1E21), seg_on: c(0x666A70), speak_soft: c(0x6C6240), plate: c(0x34383E),
    warn_soft: c(0x5C534C), warn_text: c(0xFEC187), bad_soft: c(0x54464A), bad_text: c(0xFBC3BB), 
    ok: c(0x79DCA8), hover: c(0x585D64), sel: c(0x7D724C), ava_ink: c(0xFFFFFF),
    ava: [c(0x5E656F), c(0x6B6257), c(0x566B68), c(0x6E5B62), c(0x5E6480), c(0x67704F), c(0x6A5970), c(0x59705B)],
};
static STUDIO_LIGHT: Palette = Palette {
    page: c(0xD3D2CE), side: c(0xDFDEDA), side_text: c(0x221E1A), side_dim: c(0x4C463F),
    side_faint: c(0x5F5850), side_sel: c(0xF7F7F5), side_sel_text: c(0x221E1A), side_line: c(0xC2C0BA), side_speak: c(0xA84E08),
    bg: c(0xE9E8E5), panel: c(0xF8F8F6), raised: c(0xDAD8D3), line: c(0xC8C6C0), text: c(0x221E1A),
    dim: c(0x4C463F), faint: c(0x5F5850), accent: c(0xB4540A), on: c(0xFFFFFF), soft: c(0xF3DFCB),
    accent_text: c(0x934306), speak: c(0xC05F0C), warn: c(0x805600), bad: c(0xB9331F), bad_fill: c(0xB9331F),
    rail_on: c(0xB4540A), rail_on_text: c(0xFFFFFF), seg_on: c(0xFFFFFF), speak_soft: c(0xEAD2BC), plate: c(0xE7E7E4),
    warn_soft: c(0xE4DCCC), warn_text: c(0x805600), bad_soft: c(0xF0DEDA), bad_text: c(0x932E1E), 
    ok: c(0x1D6840), hover: c(0xCDCBC6), sel: c(0xD4C3B3), ava_ink: c(0x2C2620),
    ava: [c(0xD2CDC3), c(0xE3CDB5), c(0xC4D2CB), c(0xDFC8C3), c(0xCDCDDC), c(0xD3D5BD), c(0xD9C1D7), c(0xC1D3D9)],
};
static STUDIO_DARK: Palette = Palette {
    page: c(0x2B2723), side: c(0x262220), side_text: c(0xF7F0E5), side_dim: c(0xD2C6B6),
    side_faint: c(0xAFA191), side_sel: c(0x3B352F), side_sel_text: c(0xFFF6E8), side_line: c(0x191614), side_speak: c(0xF0A83C),
    bg: c(0x2F2A26), panel: c(0x3B352F), raised: c(0x4B443C), line: c(0x1C1916), text: c(0xF7F0E5),
    dim: c(0xD2C6B6), faint: c(0xAFA191), accent: c(0xF0A83C), on: c(0x2A1B05), soft: c(0x57431F),
    accent_text: c(0xFFC46B), speak: c(0xF0A83C), warn: c(0xF2C25A), bad: c(0xE4573D), bad_fill: c(0xC43F29),
    rail_on: c(0xF0A83C), rail_on_text: c(0x2A1B05), seg_on: c(0x676057), speak_soft: c(0x685232), plate: c(0x342F2A),
    warn_soft: c(0x5A4D36), warn_text: c(0xF2C25A), bad_soft: c(0x513931), bad_text: c(0xEFB3A2), 
    ok: c(0x62D79A), hover: c(0x59524A), sel: c(0x79603C), ava_ink: c(0xFBF3E6),
    ava: [c(0x5F564C), c(0x6A5440), c(0x4F5E57), c(0x66504C), c(0x55566A), c(0x5F6147), c(0x644B62), c(0x4B5E64)],
};
static PLUM_LIGHT: Palette = Palette {
    page: c(0xF3EAF1), side: c(0xEFE3EC), side_text: c(0x2E1A32), side_dim: c(0x5C4460),
    side_faint: c(0x705775), side_sel: c(0xDCC5D7), side_sel_text: c(0x3F1C3D), side_line: c(0xE2D2DE), side_speak: c(0xB43B77),
    bg: c(0xFCF9FB), panel: c(0xF4EBF2), raised: c(0xE9DAE5), line: c(0xE7D9E3), text: c(0x2E1A32),
    dim: c(0x5C4460), faint: c(0x705775), accent: c(0x94305F), on: c(0xFFFFFF), soft: c(0xF3D9E5),
    accent_text: c(0x7F2650), speak: c(0xB43B77), warn: c(0x87550A), bad: c(0xBE2A3E), bad_fill: c(0xBE2A3E),
    rail_on: c(0x94305F), rail_on_text: c(0xFFFFFF), seg_on: c(0xFFFFFF), speak_soft: c(0xE4BFD3), plate: c(0xF4EBF2),
    warn_soft: c(0xE1D2CB), warn_text: c(0x7E4F0E), bad_soft: c(0xEDD2DB), bad_text: c(0x9A263B), 
    ok: c(0x206745), hover: c(0xDCCDD8), sel: c(0xDBBFD0), ava_ink: c(0x3A2140),
    ava: [c(0xE1CCE8), c(0xF3CFDA), c(0xD2D7EE), c(0xF1D8CA), c(0xCBE1E2), c(0xE9E0C2), c(0xCEECCB), c(0xE1ECCB)],
};
static PLUM_DARK: Palette = Palette {
    page: c(0x2E2037), side: c(0x271A2F), side_text: c(0xFAF2F8), side_dim: c(0xD8C6D8),
    side_faint: c(0xB5A0B8), side_sel: c(0x4A3357), side_sel_text: c(0xFFFFFF), side_line: c(0x372642), side_speak: c(0xF3AAC5),
    bg: c(0x30223A), panel: c(0x3D2C49), raised: c(0x4E3A5C), line: c(0x4A3757), text: c(0xFAF2F8),
    dim: c(0xD8C6D8), faint: c(0xB5A0B8), accent: c(0xF3AAC5), on: c(0x3C1129), soft: c(0x5E3850),
    accent_text: c(0xFBC6D9), speak: c(0xF3AAC5), warn: c(0xF3C077), bad: c(0xE8485C), bad_fill: c(0xCB374D),
    rail_on: c(0xF3AAC5), rail_on_text: c(0x3C1129), seg_on: c(0x6A5775), speak_soft: c(0x6B4C68), plate: c(0x362741),
    warn_soft: c(0x5C4551), warn_text: c(0xF3C077), bad_soft: c(0x53304B), bad_text: c(0xF2A6B2), 
    ok: c(0x62D79A), hover: c(0x5C4968), sel: c(0x7C5979), ava_ink: c(0xFFF6FC),
    ava: [c(0x6B4A7C), c(0x7D4A5F), c(0x4F5A86), c(0x80594A), c(0x47696F), c(0x6E6243), c(0x4D7A49), c(0x657445)],
};
static FROST_LIGHT: Palette = Palette {
    page: c(0xE1E2E5), side: c(0xF4F4F5), side_text: c(0x1C1E21), side_dim: c(0x4B4F55),
    side_faint: c(0x62666D), side_sel: c(0xDEE0E4), side_sel_text: c(0x17191C), side_line: c(0xE5E6E9), side_speak: c(0x148062),
    bg: c(0xFFFFFF), panel: c(0xF1F2F4), raised: c(0xE4E6E9), line: c(0xE3E4E8), text: c(0x1C1E21),
    dim: c(0x4B4F55), faint: c(0x62666D), accent: c(0x155D78), on: c(0xFFFFFF), soft: c(0xD5E8F0),
    accent_text: c(0x114E66), speak: c(0x148062), warn: c(0x855700), bad: c(0xBC3134), bad_fill: c(0xBC3134),
    rail_on: c(0x155D78), rail_on_text: c(0xFFFFFF), seg_on: c(0xFFFFFF), speak_soft: c(0xBAD6D0), plate: c(0xEAEBED),
    warn_soft: c(0xDFD8CB), warn_text: c(0x805402), bad_soft: c(0xEAD9DB), bad_text: c(0xA42E31), 
    ok: c(0x1C6C44), hover: c(0xD6D8DB), sel: c(0xC3D0D7), ava_ink: c(0x1F2A31),
    ava: [c(0xCBD9E1), c(0xE2D6C9), c(0xCBDDD3), c(0xE3CFD8), c(0xD3D5E8), c(0xDADCC6), c(0xDCCCE1), c(0xD1E1CC)],
};
static FROST_DARK: Palette = Palette {
    page: c(0x18191B), side: c(0x212225), side_text: c(0xF3F4F5), side_dim: c(0xC5C8CC),
    side_faint: c(0x9DA1A7), side_sel: c(0x383A3F), side_sel_text: c(0xFFFFFF), side_line: c(0x2D2F33), side_speak: c(0x8FE3C4),
    bg: c(0x26272A), panel: c(0x313337), raised: c(0x3E4045), line: c(0x393B40), text: c(0xF3F4F5),
    dim: c(0xC5C8CC), faint: c(0x9DA1A7), accent: c(0xBCE1F0), on: c(0x10303D), soft: c(0x36474F),
    accent_text: c(0xCFECF7), speak: c(0x8FE3C4), warn: c(0xEDC06C), bad: c(0xF07F7C), bad_fill: c(0xC23E3D),
    rail_on: c(0xBCE1F0), rail_on_text: c(0x10303D), seg_on: c(0x5B5D61), speak_soft: c(0x495F5A), plate: c(0x26272A),
    warn_soft: c(0x514B40), warn_text: c(0xEDC06C), bad_soft: c(0x4A3D40), bad_text: c(0xF1AEAC), 
    ok: c(0x62D79A), hover: c(0x4C4E53), sel: c(0x616D75), ava_ink: c(0xFFFFFF),
    ava: [c(0x4A5B66), c(0x5F5348), c(0x4B6157), c(0x64505A), c(0x535570), c(0x5D6048), c(0x5E4C64), c(0x50644C)],
};

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(c: Color32) -> f32 {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }
    fn ratio(a: Color32, b: Color32) -> f32 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// 8 套 × 明暗：正文 ≥ 7，次要文字、彩色字、按钮上的字 ≥ 4.5
    #[test]
    fn contrast() {
        let mut bad = Vec::new();
        for t in &THEMES {
            for (m, p) in [("浅", t.light), ("深", t.dark)] {
                let mut want = |n: &str, a: Color32, b: Color32, min: f32| {
                    let r = ratio(a, b);
                    if r < min {
                        bad.push(format!("{} {m} {n}: {r:.2} < {min}", t.name));
                    }
                };
                for (n, b) in [("正文底", p.bg), ("卡片", p.panel)] {
                    want(&format!("正文 / {n}"), p.text, b, 7.0);
                    want(&format!("次要 / {n}"), p.dim, b, 4.5);
                    want(&format!("淡字 / {n}"), p.faint, b, 4.5);
                    want(&format!("强调字 / {n}"), p.accent_text, b, 4.5);
                    want(&format!("红字 / {n}"), p.bad_text, b, 4.5);
                    want(&format!("黄字 / {n}"), p.warn_text, b, 4.5);
                    want(&format!("绿字 / {n}"), p.ok, b, 4.5);
                }
                want("正文 / 控件", p.text, p.raised, 7.0);
                want("次要 / 控件", p.dim, p.raised, 4.5);
                want("正文 / 选中", p.text, p.sel, 4.5);
                want("正文 / 悬停", p.text, p.hover, 5.5);
                want("按钮字 / 强调色", p.on, p.accent, 4.5);
                want("强调字 / 淡强调底", p.accent_text, p.soft, 4.5);
                want("白 / 红底", Color32::WHITE, p.bad_fill, 4.5);
                want("红字 / 淡红底", p.bad_text, p.bad_soft, 4.5);
                want("黄字 / 淡黄底", p.warn_text, p.warn_soft, 4.5);
                want("左栏正文", p.side_text, p.side, 7.0);
                want("左栏次要", p.side_dim, p.side, 4.5);
                want("左栏淡字", p.side_faint, p.side, 4.5);
                want("左栏选中", p.side_sel_text, p.side_sel, 4.5);
                want("服务器图标", p.rail_on_text, p.rail_on, 4.5);
                for (i, a) in p.ava.iter().enumerate() {
                    want(&format!("头像 {i}"), p.ava_ink, *a, 4.5);
                }
            }
        }
        assert!(bad.is_empty(), "看不清的颜色：\n{}", bad.join("\n"));
    }
}
