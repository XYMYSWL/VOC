//! VOC 自己画的图标（第 99-1 项）。24 × 24 网格、1.75 线宽、圆头圆角。
//! 每个图标分三层：外框线 `o`、实体面 `f`、内部细节 `d`；`x` = 「关」的状态（一道带缺口的斜线）。
//! 用 tiny-skia 按实际像素画成透明度蒙版（实体面、线条各一张），缓存成纹理；画的时候用顶点颜色着色，
//! 所以同一张蒙版能画成任意颜色，渐变就是四个顶点不同颜色。
//! 样式（线条 / 双色 / 实心 / 磁贴）和配色（跟随主题 / 多彩 / 霓虹 / 晚霞 / 单色 / 自定义）在 设置 → 外观 里选（第 99-2 项）。

use eframe::egui::{self, Color32, Pos2, Rect};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[allow(dead_code)] // 整套图标都画好了，有几个暂时没用上
pub enum Icon {
    Mic,
    MicOff,
    Headphones,
    HeadphonesOff,
    Screen,
    Music,
    Camera,
    CameraOff,
    Leave,
    Settings,
    Speaker,
    VolumeOff,
    Hash,
    Chat,
    User,
    Users,
    Shield,
    Lock,
    Key,
    Keyboard,
    Noise,
    Wave,
    Auto,
    Wifi,
    Signal,
    Chart,
    Direct,
    Relay,
    Server,
    Megaphone,
    Crown,
    Star,
    Eye,
    EyeOff,
    Pen,
    Laser,
    Arrow,
    Remote,
    Gamepad,
    Poll,
    Dice,
    Coin,
    Target,
    Edit,
    Reply,
    Undo,
    Pin,
    Attach,
    Image,
    Smile,
    File,
    Folder,
    Save,
    Upload,
    Download,
    Copy,
    Refresh,
    Trash,
    Link,
    Qr,
    Bell,
    Moon,
    Dnd,
    Globe,
    Palette,
    Info,
    Warn,
    Check,
    CheckCircle,
    XCircle,
    Close,
    Plus,
    Search,
    Menu,
    More,
    ChevronDown,
    ChevronUp,
    ChevronRight,
    Back,
    Grid,
    List,
    PopOut,
    Fullscreen,
    Logout,
    Play,
    Stop,
}

#[cfg(test)]
pub const ALL: [Icon; 86] = [
    Icon::Mic,
    Icon::MicOff,
    Icon::Headphones,
    Icon::HeadphonesOff,
    Icon::Screen,
    Icon::Music,
    Icon::Camera,
    Icon::CameraOff,
    Icon::Leave,
    Icon::Settings,
    Icon::Speaker,
    Icon::VolumeOff,
    Icon::Hash,
    Icon::Chat,
    Icon::User,
    Icon::Users,
    Icon::Shield,
    Icon::Lock,
    Icon::Key,
    Icon::Keyboard,
    Icon::Noise,
    Icon::Wave,
    Icon::Auto,
    Icon::Wifi,
    Icon::Signal,
    Icon::Chart,
    Icon::Direct,
    Icon::Relay,
    Icon::Server,
    Icon::Megaphone,
    Icon::Crown,
    Icon::Star,
    Icon::Eye,
    Icon::EyeOff,
    Icon::Pen,
    Icon::Laser,
    Icon::Arrow,
    Icon::Remote,
    Icon::Gamepad,
    Icon::Poll,
    Icon::Dice,
    Icon::Coin,
    Icon::Target,
    Icon::Edit,
    Icon::Reply,
    Icon::Undo,
    Icon::Pin,
    Icon::Attach,
    Icon::Image,
    Icon::Smile,
    Icon::File,
    Icon::Folder,
    Icon::Save,
    Icon::Upload,
    Icon::Download,
    Icon::Copy,
    Icon::Refresh,
    Icon::Trash,
    Icon::Link,
    Icon::Qr,
    Icon::Bell,
    Icon::Moon,
    Icon::Dnd,
    Icon::Globe,
    Icon::Palette,
    Icon::Info,
    Icon::Warn,
    Icon::Check,
    Icon::CheckCircle,
    Icon::XCircle,
    Icon::Close,
    Icon::Plus,
    Icon::Search,
    Icon::Menu,
    Icon::More,
    Icon::ChevronDown,
    Icon::ChevronUp,
    Icon::ChevronRight,
    Icon::Back,
    Icon::Grid,
    Icon::List,
    Icon::PopOut,
    Icon::Fullscreen,
    Icon::Logout,
    Icon::Play,
    Icon::Stop,
];

// ---------------------------------------------------------------- 图形

/// 一个图标：o 外框线（描边），f 实体面（填充，奇偶规则），d 内部细节（描边；实心样式里挖空），x 关（带缺口斜线），hue 多彩配色时的颜色（0 = 结构性图标，不上色）
struct Def {
    o: &'static str,
    f: &'static str,
    d: &'static str,
    x: bool,
    hue: u32,
}

const fn def(o: &'static str, f: &'static str, d: &'static str, x: bool, hue: u32) -> Def {
    Def { o, f, d, x, hue }
}

const MIC: &str = "M12 3.25a3.25 3.25 0 0 1 3.25 3.25v5a3.25 3.25 0 0 1-6.5 0v-5A3.25 3.25 0 0 1 12 3.25z";
const MIC_O: &str = "M12 3.25a3.25 3.25 0 0 1 3.25 3.25v5a3.25 3.25 0 0 1-6.5 0v-5A3.25 3.25 0 0 1 12 3.25z M5.75 11.25a6.25 6.25 0 0 0 12.5 0 M12 17.5v3.25";
const CUPS: &str = "M4.25 15.25a1.5 1.5 0 0 1 1.5-1.5h1a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-1a1.5 1.5 0 0 1-1.5-1.5z M15.75 15.25a1.5 1.5 0 0 1 1.5-1.5h1a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-1a1.5 1.5 0 0 1-1.5-1.5z";
const HP_O: &str = "M4.25 15.5V12a7.75 7.75 0 0 1 15.5 0v3.5 M4.25 15.25a1.5 1.5 0 0 1 1.5-1.5h1a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-1a1.5 1.5 0 0 1-1.5-1.5z M15.75 15.25a1.5 1.5 0 0 1 1.5-1.5h1a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1-1.5 1.5h-1a1.5 1.5 0 0 1-1.5-1.5z";
const SCR: &str = "M5.25 4h13.5a2 2 0 0 1 2 2v8.5a2 2 0 0 1-2 2H5.25a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z";
const CAM: &str = "M5.25 6h8.5a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-8.5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z";
const CAM_O: &str = "M5.25 6h8.5a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-8.5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z M15.75 10.25l4.2-2.45a.6.6 0 0 1 .9.52v7.36a.6.6 0 0 1-.9.52l-4.2-2.45";
const PHONE: &str = "M2.9 14.1c-.35-1.15.1-2.3 1.1-2.9C6.2 9.85 9 9.2 12 9.2s5.8.65 8 2c1 .6 1.45 1.75 1.1 2.9l-.3.95c-.25.8-1.05 1.3-1.9 1.15l-2.45-.45c-.75-.15-1.3-.8-1.3-1.55V12.6c-2.1-.6-4.2-.6-6.3 0v1.65c0 .75-.55 1.4-1.3 1.55l-2.45.45c-.85.15-1.65-.35-1.9-1.15z";
const GEAR: &str = "M18.69 9.95L21.03 10.24L21.03 13.76L18.69 14.05L18.18 15.29L19.63 17.14L17.14 19.63L15.29 18.18L14.05 18.69L13.76 21.03L10.24 21.03L9.95 18.69L8.71 18.18L6.86 19.63L4.37 17.14L5.82 15.29L5.31 14.05L2.97 13.76L2.97 10.24L5.31 9.95L5.82 8.71L4.37 6.86L6.86 4.37L8.71 5.82L9.95 5.31L10.24 2.97L13.76 2.97L14.05 5.31L15.29 5.82L17.14 4.37L19.63 6.86L18.18 8.71z M12 9.25a2.75 2.75 0 1 1 0 5.5a2.75 2.75 0 1 1 0-5.5z";
const SPK: &str = "M3.75 10a1 1 0 0 1 1-1H7.5l4.1-3.6a.6.6 0 0 1 1 .45v12.3a.6.6 0 0 1-1 .45L7.5 15H4.75a1 1 0 0 1-1-1z";
const BUBBLE: &str = "M5.5 4.75h13a1.75 1.75 0 0 1 1.75 1.75v8.5a1.75 1.75 0 0 1-1.75 1.75H10.5l-4.2 3.15a.5.5 0 0 1-.8-.4v-2.75a1.75 1.75 0 0 1-1.75-1.75V6.5A1.75 1.75 0 0 1 5.5 4.75z";
const SHIELD: &str = "M12 3.25 19 6v5.25c0 4.4-2.9 8.05-7 9.5-4.1-1.45-7-5.1-7-9.5V6z";
const LOCK: &str = "M6.25 10.75h11.5a1.5 1.5 0 0 1 1.5 1.5v7a1.5 1.5 0 0 1-1.5 1.5H6.25a1.5 1.5 0 0 1-1.5-1.5v-7a1.5 1.5 0 0 1 1.5-1.5z";
const KBD: &str = "M4.75 6.5h14.5a1.75 1.75 0 0 1 1.75 1.75v7.5a1.75 1.75 0 0 1-1.75 1.75H4.75A1.75 1.75 0 0 1 3 15.75v-7.5A1.75 1.75 0 0 1 4.75 6.5z";
const SPARK: &str = "M17.75 3.75l.95 2.3 2.3.95-2.3.95-.95 2.3-.95-2.3-2.3-.95 2.3-.95z";
const SPARKS: &str = "M11 3.5l1.7 4.55 4.55 1.7-4.55 1.7L11 16l-1.7-4.55L4.75 9.75l4.55-1.7z M18 14.5l.8 1.95 1.95.8-1.95.8-.8 1.95-.8-1.95-1.95-.8 1.95-.8z";
const ENDS: &str = "M5 9.75a2.25 2.25 0 1 1 0 4.5a2.25 2.25 0 1 1 0-4.5z M19 9.75a2.25 2.25 0 1 1 0 4.5a2.25 2.25 0 1 1 0-4.5z";
const SRV: &str = "M5.5 4h13a1.5 1.5 0 0 1 1.5 1.5v3a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 8.5v-3A1.5 1.5 0 0 1 5.5 4z M5.5 14h13a1.5 1.5 0 0 1 1.5 1.5v3a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 18.5v-3A1.5 1.5 0 0 1 5.5 14z";
const MEGA: &str = "M4 10.25A1.25 1.25 0 0 1 5.25 9H8l8.25-4.25v14.5L8 15H5.25A1.25 1.25 0 0 1 4 13.75z";
const CROWN: &str = "M4 8.25l4 3.5 4-6 4 6 4-3.5-1.5 10.25h-13z";
const STAR: &str = "M12 3.75l2.47 5.01 5.53.8-4 3.9.94 5.5L12 16.36 7.06 18.96 8 13.46l-4-3.9 5.53-.8z";
const EYE_O: &str = "M2.75 12C4.6 8 8 5.75 12 5.75s7.4 2.25 9.25 6.25C19.4 16 16 18.25 12 18.25S4.6 16 2.75 12z M12 9.25a2.75 2.75 0 1 1 0 5.5a2.75 2.75 0 1 1 0-5.5z";
const EYE_F: &str = "M12 9.25a2.75 2.75 0 1 1 0 5.5a2.75 2.75 0 1 1 0-5.5z";
const PEN: &str = "M15.5 4.75l3.75 3.75L9 18.75l-4.75 1 1-4.75z";
const CURSOR: &str = "M5 3.75 18.25 10.1l-5.8 1.8-2.55 5.85z";
const PAD: &str = "M7.5 7h9a4.5 4.5 0 0 1 4.37 3.43l1 4.1a2.6 2.6 0 0 1-4.5 2.3L15.5 15h-7l-1.87 1.83a2.6 2.6 0 0 1-4.5-2.3l1-4.1A4.5 4.5 0 0 1 7.5 7z";
const POLL: &str = "M4.5 11.5h3v8h-3z M10.5 5h3v14.5h-3z M16.5 9h3v10.5h-3z";
const DICE: &str = "M6 3.75h12A2.25 2.25 0 0 1 20.25 6v12A2.25 2.25 0 0 1 18 20.25H6A2.25 2.25 0 0 1 3.75 18V6A2.25 2.25 0 0 1 6 3.75z";
const C825: &str = "M12 3.75a8.25 8.25 0 1 1 0 16.5a8.25 8.25 0 1 1 0-16.5z";
const C875: &str = "M12 3.25a8.75 8.75 0 1 1 0 17.5a8.75 8.75 0 1 1 0-17.5z";
const C85: &str = "M12 3.5a8.5 8.5 0 1 1 0 17a8.5 8.5 0 1 1 0-17z";
const EDIT: &str = "M14.75 4.75l3.5 3.5L9.5 17H6v-3.5z";
const PIN: &str = "M10 3.75v5.5L6.75 13v1.75h10.5V13L14 9.25v-5.5z";
const IMG: &str = "M5.25 4.25h13.5a1.5 1.5 0 0 1 1.5 1.5v12.5a1.5 1.5 0 0 1-1.5 1.5H5.25a1.5 1.5 0 0 1-1.5-1.5V5.75a1.5 1.5 0 0 1 1.5-1.5z";
const FILE: &str = "M6.75 3.75h7l4.5 4.5v10.5a1.5 1.5 0 0 1-1.5 1.5H6.75a1.5 1.5 0 0 1-1.5-1.5V5.25a1.5 1.5 0 0 1 1.5-1.5z";
const FOLDER: &str = "M3.75 7a1.75 1.75 0 0 1 1.75-1.75h4l2 2.25h7a1.75 1.75 0 0 1 1.75 1.75v8.5a1.75 1.75 0 0 1-1.75 1.75h-13a1.75 1.75 0 0 1-1.75-1.75z";
const SAVE: &str = "M5.25 3.75h10.5l4.5 4.5v10.5a1.5 1.5 0 0 1-1.5 1.5H5.25a1.5 1.5 0 0 1-1.5-1.5V5.25a1.5 1.5 0 0 1 1.5-1.5z";
const COPY_F: &str = "M9.25 8.25h9a1.5 1.5 0 0 1 1.5 1.5v9a1.5 1.5 0 0 1-1.5 1.5h-9a1.5 1.5 0 0 1-1.5-1.5v-9a1.5 1.5 0 0 1 1.5-1.5z";
const TRASH_F: &str = "M6.25 6.75l.9 12.1a1.5 1.5 0 0 0 1.5 1.4h6.7a1.5 1.5 0 0 0 1.5-1.4l.9-12.1z";
const QR_F: &str = "M4 4h6v6H4z M14 4h6v6h-6z M4 14h6v6H4z";
const KEY_F: &str = "M8 11.75a4.25 4.25 0 1 1 0 8.5a4.25 4.25 0 1 1 0-8.5z";
const BELL: &str = "M6.25 16.5V11a5.75 5.75 0 0 1 11.5 0v5.5l1.5 1.75H4.75z";
const MOON: &str = "M19.5 14.75A7.75 7.75 0 0 1 9.25 4.5a7.75 7.75 0 1 0 10.25 10.25z";
const PALETTE: &str = "M12 3.5a8.5 8.5 0 0 0 0 17c1 0 1.6-.75 1.6-1.6 0-.45-.17-.8-.43-1.1a1.5 1.5 0 0 1 1.13-2.5h1.95A4.25 4.25 0 0 0 20.5 11c0-4.15-3.8-7.5-8.5-7.5z";
const WARN: &str = "M10.3 4.4a2 2 0 0 1 3.4 0l7.15 12.6a2 2 0 0 1-1.7 3H4.85a2 2 0 0 1-1.7-3z";
const SEARCH_F: &str = "M10.75 4.25a6.5 6.5 0 1 1 0 13a6.5 6.5 0 1 1 0-13z";
const GRID: &str = "M4.25 4.25h6v6h-6z M13.75 4.25h6v6h-6z M4.25 13.75h6v6h-6z M13.75 13.75h6v6h-6z";
const PLAY: &str = "M7.5 5.6a.9.9 0 0 1 1.37-.77l10.1 6.4a.9.9 0 0 1 0 1.54l-10.1 6.4a.9.9 0 0 1-1.37-.77z";
const STOP: &str = "M7 5.5h10A1.5 1.5 0 0 1 18.5 7v10a1.5 1.5 0 0 1-1.5 1.5H7A1.5 1.5 0 0 1 5.5 17V7A1.5 1.5 0 0 1 7 5.5z";

// 多彩配色的颜色（深色主题；浅色主题自动压暗一些）
const GREEN: u32 = 0x3DD68C;
const SKY: u32 = 0x38BDF8;
const INDIGO: u32 = 0x8B93FF;
const PINK: u32 = 0xE879F9;
const ORANGE: u32 = 0xFB923C;
const RED: u32 = 0xF87171;
const AMBER: u32 = 0xFBBF24;
const SLATE: u32 = 0x94A3B8;
const ROSE: u32 = 0xF472B6;
const MINT: u32 = 0x34D399;
const BLUE: u32 = 0x60A5FA;
const TEAL: u32 = 0x2DD4BF;
const YELLOW: u32 = 0xFACC15;
const LIME: u32 = 0x4ADE80;
const VIOLET: u32 = 0xA78BFA;
const ZINC: u32 = 0xA1A1AA;

fn def_of(i: Icon) -> Def {
    use Icon::*;
    match i {
        Mic => def(MIC_O, MIC, "", false, GREEN),
        MicOff => def(MIC_O, MIC, "", true, GREEN),
        Headphones => def(HP_O, CUPS, "", false, SKY),
        HeadphonesOff => def(HP_O, CUPS, "", true, SKY),
        Screen => def(concat!("M5.25 4h13.5a2 2 0 0 1 2 2v8.5a2 2 0 0 1-2 2H5.25a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z", " M8.5 20.25h7"), SCR, "M12 13V7.75 M9.5 10.25 12 7.75l2.5 2.5", false, INDIGO),
        Music => def(
            "M9 17V5.75l10-2V15 M9 8.75l10-2 M6.5 14.5a2.5 2.5 0 1 1 0 5a2.5 2.5 0 1 1 0-5z M16.5 12.5a2.5 2.5 0 1 1 0 5a2.5 2.5 0 1 1 0-5z",
            "M6.5 14.5a2.5 2.5 0 1 1 0 5a2.5 2.5 0 1 1 0-5z M16.5 12.5a2.5 2.5 0 1 1 0 5a2.5 2.5 0 1 1 0-5z M9 5.75l10-2v3l-10 2z",
            "",
            false,
            PINK,
        ),
        Camera => def(CAM_O, CAM, "", false, ORANGE),
        CameraOff => def(CAM_O, CAM, "", true, ORANGE),
        Leave => def(PHONE, PHONE, "", false, RED),
        Settings => def(GEAR, GEAR, "", false, ZINC),
        Speaker => def(concat!("M3.75 10a1 1 0 0 1 1-1H7.5l4.1-3.6a.6.6 0 0 1 1 .45v12.3a.6.6 0 0 1-1 .45L7.5 15H4.75a1 1 0 0 1-1-1z", " M16 9.25a4 4 0 0 1 0 5.5 M18.6 6.6a7.75 7.75 0 0 1 0 10.8"), SPK, "", false, SLATE),
        VolumeOff => def(concat!("M3.75 10a1 1 0 0 1 1-1H7.5l4.1-3.6a.6.6 0 0 1 1 .45v12.3a.6.6 0 0 1-1 .45L7.5 15H4.75a1 1 0 0 1-1-1z", " M16.25 9.75l4.5 4.5 M20.75 9.75l-4.5 4.5"), SPK, "", false, SLATE),
        Hash => def("M9.75 3.75 8.25 20.25 M15.75 3.75l-1.5 16.5 M4.5 8.75h15.5 M3.75 15.25h15.5", "", "", false, 0),
        Chat => def(BUBBLE, BUBBLE, "M8 9.25h8 M8 12.5h5", false, AMBER),
        User => def("M12 4a3.75 3.75 0 1 1 0 7.5a3.75 3.75 0 1 1 0-7.5z M4.75 20a7.25 7.25 0 0 1 14.5 0", "M12 4a3.75 3.75 0 1 1 0 7.5a3.75 3.75 0 1 1 0-7.5z", "", false, ROSE),
        Users => def(
            "M9 4.75a3.25 3.25 0 1 1 0 6.5a3.25 3.25 0 1 1 0-6.5z M3 19.5a6 6 0 0 1 12 0 M15.5 4.9a3.25 3.25 0 0 1 0 6.2 M17.5 13.9a6 6 0 0 1 3.5 5.6",
            "M9 4.75a3.25 3.25 0 1 1 0 6.5a3.25 3.25 0 1 1 0-6.5z",
            "",
            false,
            ROSE,
        ),
        Shield => def(SHIELD, SHIELD, "M9 12l2.1 2.1L15.25 10", false, MINT),
        Lock => def(concat!("M6.25 10.75h11.5a1.5 1.5 0 0 1 1.5 1.5v7a1.5 1.5 0 0 1-1.5 1.5H6.25a1.5 1.5 0 0 1-1.5-1.5v-7a1.5 1.5 0 0 1 1.5-1.5z", " M8.25 10.75V7.5a3.75 3.75 0 0 1 7.5 0v3.25"), LOCK, "M12 14.5v2.25", false, MINT),
        Key => def("M8 11.75a4.25 4.25 0 1 1 0 8.5a4.25 4.25 0 1 1 0-8.5z M11 13 19.5 4.5 M16.5 7.5l2.25 2.25 M14.25 9.75l1.75 1.75", KEY_F, "", false, AMBER),
        Keyboard => def(KBD, KBD, "M7 10h.01 M10.33 10h.01 M13.66 10h.01 M17 10h.01 M8.5 13.75h7", false, BLUE),
        Noise => def(concat!("M2.75 15c1.3 0 1.7-3.5 3-3.5s1.7 3.5 3 3.5 1.7-3.5 3-3.5 1.7 3.5 3 3.5", " M17.75 3.75l.95 2.3 2.3.95-2.3.95-.95 2.3-.95-2.3-2.3-.95 2.3-.95z"), SPARK, "", false, TEAL),
        Wave => def("M3.5 12h.01 M7 9.5v5 M10.5 5.5v13 M14 8v8 M17.5 10.25v3.5 M20.5 12h.01", "", "", false, TEAL),
        Auto => def(SPARKS, SPARKS, "", false, YELLOW),
        Wifi => def("M2.75 9.25a13.25 13.25 0 0 1 18.5 0 M5.75 12.5a8.75 8.75 0 0 1 12.5 0 M8.85 15.75a4.4 4.4 0 0 1 6.3 0 M12 19.25h.01", "", "", false, LIME),
        Signal => def("M5 18.5v-2.5 M9.5 18.5v-5 M14 18.5v-8 M18.5 18.5V5.5", "", "", false, LIME),
        Chart => def("M4 4.5v15.25h16 M7.5 15l3.75-4.25 3 2.75 5-6.25", "", "", false, LIME),
        Direct => def(concat!("M5 9.75a2.25 2.25 0 1 1 0 4.5a2.25 2.25 0 1 1 0-4.5z M19 9.75a2.25 2.25 0 1 1 0 4.5a2.25 2.25 0 1 1 0-4.5z", " M7.25 12h9.5"), ENDS, "", false, LIME),
        Relay => def(
            concat!("M5 9.75a2.25 2.25 0 1 1 0 4.5a2.25 2.25 0 1 1 0-4.5z M19 9.75a2.25 2.25 0 1 1 0 4.5a2.25 2.25 0 1 1 0-4.5z", " M7.25 12h2 M14.75 12h2 M12 9.25 14.75 12 12 14.75 9.25 12z"),
            "M12 9.25 14.75 12 12 14.75 9.25 12z",
            "",
            false,
            TEAL,
        ),
        Server => def(SRV, SRV, "M7.5 7h.01 M7.5 17h.01", false, SLATE),
        Megaphone => def(concat!("M4 10.25A1.25 1.25 0 0 1 5.25 9H8l8.25-4.25v14.5L8 15H5.25A1.25 1.25 0 0 1 4 13.75z", " M8 15l1.25 4.25 M19.5 9.5v5"), MEGA, "", false, AMBER),
        Crown => def(CROWN, CROWN, "", false, AMBER),
        Star => def(STAR, STAR, "", false, AMBER),
        Eye => def(EYE_O, EYE_F, "", false, BLUE),
        EyeOff => def(EYE_O, EYE_F, "", true, BLUE),
        Pen => def(concat!("M15.5 4.75l3.75 3.75L9 18.75l-4.75 1 1-4.75z", " M13.5 6.75l3.75 3.75"), PEN, "", false, YELLOW),
        Laser => def(
            "M12 9.5a2.5 2.5 0 1 1 0 5a2.5 2.5 0 1 1 0-5z M12 3.5v2 M12 18.5v2 M3.5 12h2 M18.5 12h2 M6 6l1.4 1.4 M16.6 16.6 18 18 M18 6l-1.4 1.4 M7.4 16.6 6 18",
            "M12 9.5a2.5 2.5 0 1 1 0 5a2.5 2.5 0 1 1 0-5z",
            "",
            false,
            RED,
        ),
        Arrow => def("M5 19 18.5 5.5 M10.5 5.5h8v8", "", "", false, 0),
        Remote => def(concat!("M5 3.75 18.25 10.1l-5.8 1.8-2.55 5.85z", " M15.5 15.5l4 4"), CURSOR, "", false, VIOLET),
        Gamepad => def(PAD, PAD, "M8 10v3 M6.5 11.5h3 M15.5 10.75h.01 M17.25 12.5h.01", false, VIOLET),
        Poll => def(POLL, POLL, "", false, BLUE),
        Dice => def(DICE, DICE, "M8.5 8.5h.01 M15.5 8.5h.01 M12 12h.01 M8.5 15.5h.01 M15.5 15.5h.01", false, ROSE),
        Coin => def(C825, C825, "M12 7.5a4.5 4.5 0 1 1 0 9a4.5 4.5 0 1 1 0-9z", false, AMBER),
        Target => def(concat!("M12 3.5a8.5 8.5 0 1 1 0 17a8.5 8.5 0 1 1 0-17z", " M12 7.5a4.5 4.5 0 1 1 0 9a4.5 4.5 0 1 1 0-9z"), "M12 7.5a4.5 4.5 0 1 1 0 9a4.5 4.5 0 1 1 0-9z", "M12 12h.01", false, RED),
        Edit => def(concat!("M4.5 19.75h15", " M14.75 4.75l3.5 3.5L9.5 17H6v-3.5z"), EDIT, "", false, YELLOW),
        Reply => def("M9.5 6 4.25 11.25 9.5 16.5 M4.25 11.25H14a5.75 5.75 0 0 1 5.75 5.75v1.5", "", "", false, 0),
        Undo => def("M9 14 4.5 9.5 9 5 M4.5 9.5H15a4.75 4.75 0 0 1 0 9.5h-3", "", "", false, 0),
        Pin => def(concat!("M9 3.75h6", " M10 3.75v5.5L6.75 13v1.75h10.5V13L14 9.25v-5.5 M12 14.75v5.75"), PIN, "", false, RED),
        Attach => def("M19.5 11.25l-7.6 7.6a4.6 4.6 0 0 1-6.5-6.5l7.95-7.95a3.05 3.05 0 0 1 4.3 4.3l-7.9 7.9a1.5 1.5 0 0 1-2.12-2.12l7.25-7.25", "", "", false, 0),
        Image => def(IMG, IMG, "M9 8.25a1.5 1.5 0 1 1 0 3a1.5 1.5 0 1 1 0-3z M20.25 15.25 15.5 10.5 5 19.75", false, SKY),
        Smile => def(C875, C875, "M8.75 14.25a4 4 0 0 0 6.5 0 M9.25 9.75h.01 M14.75 9.75h.01", false, AMBER),
        File => def(concat!("M6.75 3.75h7l4.5 4.5v10.5a1.5 1.5 0 0 1-1.5 1.5H6.75a1.5 1.5 0 0 1-1.5-1.5V5.25a1.5 1.5 0 0 1 1.5-1.5z", " M13.75 3.75v4.5h4.5"), FILE, "", false, SLATE),
        Folder => def(FOLDER, FOLDER, "", false, AMBER),
        Save => def(concat!("M5.25 3.75h10.5l4.5 4.5v10.5a1.5 1.5 0 0 1-1.5 1.5H5.25a1.5 1.5 0 0 1-1.5-1.5V5.25a1.5 1.5 0 0 1 1.5-1.5z", " M8 3.75v4.5h7v-4.5 M7.5 20.25v-6h9v6"), SAVE, "", false, BLUE),
        Upload => def("M12 15V4.5 M7.75 8.75 12 4.5l4.25 4.25 M4.5 14.5v3.25a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2V14.5", "", "", false, 0),
        Download => def("M12 4.5V15 M7.75 10.75 12 15l4.25-4.25 M4.5 14.5v3.25a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2V14.5", "", "", false, 0),
        Copy => def(concat!("M9.25 8.25h9a1.5 1.5 0 0 1 1.5 1.5v9a1.5 1.5 0 0 1-1.5 1.5h-9a1.5 1.5 0 0 1-1.5-1.5v-9a1.5 1.5 0 0 1 1.5-1.5z", " M15.75 8.25V5.75a1.5 1.5 0 0 0-1.5-1.5h-8.5a1.5 1.5 0 0 0-1.5 1.5v8.5a1.5 1.5 0 0 0 1.5 1.5h2"), COPY_F, "", false, 0),
        Refresh => def("M19.25 12a7.25 7.25 0 1 1-2.12-5.13 M19.5 4.5v3.75h-3.75", "", "", false, 0),
        Trash => def(concat!("M4.5 6.75h15 M9.5 6.75V5a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v1.75", " M6.25 6.75l.9 12.1a1.5 1.5 0 0 0 1.5 1.4h6.7a1.5 1.5 0 0 0 1.5-1.4l.9-12.1"), TRASH_F, "M10.25 10.5v6 M13.75 10.5v6", false, RED),
        Link => def("M10 14a4 4 0 0 0 5.66 0l3-3a4 4 0 0 0-5.66-5.66l-1 1 M14 10a4 4 0 0 0-5.66 0l-3 3a4 4 0 0 0 5.66 5.66l1-1", "", "", false, BLUE),
        Qr => def(concat!("M4 4h6v6H4z M14 4h6v6h-6z M4 14h6v6H4z", " M14 14h2.5 M14 17v3 M17 17h3 M19.5 14v.01 M17 20h3"), QR_F, "", false, 0),
        Bell => def(concat!("M6.25 16.5V11a5.75 5.75 0 0 1 11.5 0v5.5l1.5 1.75H4.75z", " M10 20.25a2.25 2.25 0 0 0 4 0"), BELL, "", false, AMBER),
        Moon => def(MOON, MOON, "", false, AMBER),
        Dnd => def(C85, C85, "M8 12h8", false, RED),
        Globe => def(
            concat!("M12 3.25a8.75 8.75 0 1 1 0 17.5a8.75 8.75 0 1 1 0-17.5z", " M3.5 12h17 M12 3.25c2.3 2.4 3.5 5.3 3.5 8.75s-1.2 6.35-3.5 8.75c-2.3-2.4-3.5-5.3-3.5-8.75S9.7 5.65 12 3.25z"),
            C875,
            "",
            false,
            SKY,
        ),
        Palette => def(PALETTE, PALETTE, "M7.75 11.5h.01 M10 7.75h.01 M14.25 7.75h.01 M16.5 11h.01", false, ROSE),
        Info => def(C875, C875, "M12 11v5.25 M12 7.75h.01", false, SLATE),
        Warn => def(WARN, WARN, "M12 9.5v4 M12 16.75h.01", false, AMBER),
        Check => def("M5 12.5l4.5 4.5L19 7.5", "", "", false, 0),
        CheckCircle => def(C875, C875, "M8.5 12.25l2.4 2.4 4.6-4.9", false, LIME),
        XCircle => def(C875, C875, "M9.5 9.5l5 5 M14.5 9.5l-5 5", false, RED),
        Close => def("M6.5 6.5l11 11 M17.5 6.5l-11 11", "", "", false, 0),
        Plus => def("M12 5v14 M5 12h14", "", "", false, 0),
        Search => def(concat!("M10.75 4.25a6.5 6.5 0 1 1 0 13a6.5 6.5 0 1 1 0-13z", " M15.6 15.6 20 20"), SEARCH_F, "", false, 0),
        Menu => def("M4 7h16 M4 12h16 M4 17h16", "", "", false, 0),
        More => def("M6 12h.01 M12 12h.01 M18 12h.01", "", "", false, 0),
        ChevronDown => def("M7 10l5 5 5-5", "", "", false, 0),
        ChevronUp => def("M7 14l5-5 5 5", "", "", false, 0),
        ChevronRight => def("M10 7l5 5-5 5", "", "", false, 0),
        Back => def("M14.5 6.5 9 12l5.5 5.5", "", "", false, 0),
        Grid => def(GRID, GRID, "", false, 0),
        List => def("M9 6.5h11 M9 12h11 M9 17.5h11 M4.5 6.5h.01 M4.5 12h.01 M4.5 17.5h.01", "", "", false, 0),
        PopOut => def("M14 4h6v6 M20 4l-8.5 8.5 M18 13.5V18a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4.5", "", "", false, 0),
        Fullscreen => def("M4 9V5.5A1.5 1.5 0 0 1 5.5 4H9 M15 4h3.5A1.5 1.5 0 0 1 20 5.5V9 M20 15v3.5a1.5 1.5 0 0 1-1.5 1.5H15 M9 20H5.5A1.5 1.5 0 0 1 4 18.5V15", "", "", false, 0),
        Logout => def("M9.5 20H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h3.5 M15.5 16.25 19.75 12 15.5 7.75 M19.75 12H9.5", "", "", false, 0),
        Play => def(PLAY, PLAY, "", false, LIME),
        Stop => def(STOP, STOP, "", false, RED),
    }
}

// ---------------------------------------------------------------- 样式和配色

/// 图标样式（设置 → 外观）
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Style {
    Line,
    Duo,
    Solid,
    /// 白色图标放在彩色圆角方块上：只用在按钮位（底部控制台、设置导航），别处按双色画
    Tile,
}
pub const STYLES: [Style; 4] = [Style::Line, Style::Duo, Style::Solid, Style::Tile];

/// 图标配色
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pal {
    Theme,
    Multi,
    Neon,
    Sunset,
    Mono,
    Custom,
}
pub const PALS: [Pal; 6] = [Pal::Theme, Pal::Multi, Pal::Neon, Pal::Sunset, Pal::Mono, Pal::Custom];

/// 4 = 跟着主题走（默认）
pub const FOLLOW: u8 = 4;
static STYLE: AtomicU8 = AtomicU8::new(FOLLOW);
static PAL: AtomicU8 = AtomicU8::new(0);
static CUSTOM: AtomicU32 = AtomicU32::new(0xFF8FB1);

/// 每帧按设置调一次（第 99-2 项）
pub fn configure(style: u8, pal: u8, custom: [u8; 3]) {
    STYLE.store(style.min(FOLLOW), Ordering::Relaxed);
    PAL.store(pal.min(5), Ordering::Relaxed);
    CUSTOM.store(u32::from_be_bytes([0, custom[0], custom[1], custom[2]]), Ordering::Relaxed);
}
pub fn style() -> Style {
    match STYLE.load(Ordering::Relaxed) {
        FOLLOW => crate::theme::shape().icon,
        i => STYLES[i as usize % 4],
    }
}
pub fn pal() -> Pal {
    PALS[PAL.load(Ordering::Relaxed) as usize % 6]
}
fn custom() -> Color32 {
    let v = CUSTOM.load(Ordering::Relaxed);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
/// 浅色主题下压暗一些，白底上看得清
fn on_theme(c: Color32) -> Color32 {
    if crate::theme::is_light() {
        Color32::from_rgb((c.r() as f32 * 0.72) as u8, (c.g() as f32 * 0.72) as u8, (c.b() as f32 * 0.72) as u8)
    } else {
        c
    }
}
/// 渐变两端
fn gradient(p: Pal) -> (Color32, Color32) {
    let light = crate::theme::is_light();
    match (p, light) {
        (Pal::Neon, false) => (rgb(0x2EE6D6), rgb(0x9F6BFF)),
        (Pal::Neon, true) => (rgb(0x0E9F94), rgb(0x7C3AED)),
        (Pal::Sunset, false) => (rgb(0xFFC15E), rgb(0xFF4F7B)),
        (_, _) => (rgb(0xE08A00), rgb(0xE11D48)),
    }
}
/// 配色的样板颜色（设置页里画色块用）：渐变两端相同 = 纯色
pub fn pal_swatch(p: Pal) -> (Color32, Color32) {
    match p {
        Pal::Theme => (crate::theme::ACCENT(), crate::theme::ACCENT()),
        Pal::Multi => (rgb(GREEN), rgb(PINK)),
        Pal::Neon | Pal::Sunset => gradient(p),
        Pal::Mono => (crate::theme::TEXT(), crate::theme::TEXT()),
        Pal::Custom => (custom(), custom()),
    }
}
/// 多彩配色里的几种颜色（色块用）
pub fn multi_hues() -> [Color32; 6] {
    [rgb(GREEN), rgb(SKY), rgb(INDIGO), rgb(PINK), rgb(ORANGE), rgb(AMBER)]
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// 墨色：纯色或左上 → 右下的渐变
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ink {
    Solid(Color32),
    Grad(Color32, Color32),
}
impl Ink {
    pub fn mid(self) -> Color32 {
        match self {
            Ink::Solid(c) => c,
            Ink::Grad(a, b) => lerp(a, b, 0.5),
        }
    }
}

/// 怎么上色
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tint {
    /// 普通图标：按用户选的配色；「跟随主题」时线条就用这个颜色
    Auto(Color32),
    /// 开着的状态（强调色）
    On,
    /// 固定颜色：红色（闭麦 / 静音 / 离开 / 危险）、彩色按钮上的白色、绿色的连接状态……任何配色下都不变
    Fixed(Color32),
}

/// 旧接口传进来的颜色 → 上色方式：正文 / 次要 / 淡色字 = 跟配色；强调色 = 开着；别的颜色（红、绿、黄、白……）= 固定
pub fn tint_of(c: Color32) -> Tint {
    use crate::theme as th;
    if [th::TEXT(), th::TEXT_DIM(), th::TEXT_FAINT(), th::SIDE_TEXT(), th::SIDE_DIM(), th::SIDE_FAINT(), th::SIDE_SEL_TEXT()].contains(&c) {
        Tint::Auto(c)
    } else if c == th::ACCENT() || c == th::ACCENT_TEXT() {
        Tint::On
    } else {
        Tint::Fixed(c)
    }
}

/// 线条和实体面各用什么颜色
pub fn inks(icon: Icon, tint: Tint) -> (Ink, Ink) {
    inks_in(icon, tint, pal())
}
fn inks_in(icon: Icon, tint: Tint, p: Pal) -> (Ink, Ink) {
    use crate::theme as th;
    let hue = def_of(icon).hue;
    let structural = hue == 0;
    let s = Ink::Solid;
    match tint {
        Tint::Fixed(c) => (s(c), s(c)),
        Tint::On => match p {
            Pal::Theme => (s(th::ACCENT_TEXT()), s(soft_body(th::ACCENT_TEXT()))),
            Pal::Multi if !structural => (s(on_theme(rgb(hue))), s(on_theme(rgb(hue)))),
            Pal::Multi => (s(th::ACCENT_TEXT()), s(th::ACCENT_TEXT())),
            Pal::Neon | Pal::Sunset => {
                let (a, b) = gradient(p);
                (Ink::Grad(a, b), Ink::Grad(a, b))
            }
            Pal::Mono => (s(th::TEXT()), s(th::TEXT())),
            Pal::Custom => (s(custom()), s(custom())),
        },
        Tint::Auto(c) => {
            // 淡色字（不重要、没选中）连实体面也用淡色，不抢眼
            let faint = c == th::TEXT_FAINT() || c == th::SIDE_FAINT();
            match p {
                Pal::Theme => (s(c), s(soft_body(c))),
                _ if structural || faint => (s(c), s(c)),
                Pal::Multi => (s(on_theme(rgb(hue))), s(on_theme(rgb(hue)))),
                Pal::Neon | Pal::Sunset => {
                    let (a, b) = gradient(p);
                    (Ink::Grad(a, b), Ink::Grad(a, b))
                }
                Pal::Mono => (s(c), s(c)),
                Pal::Custom => (s(custom()), s(custom())),
            }
        }
    }
}

/// 双色样式的实体面：比线条淡一档（实心样式不变）
fn soft_body(c: Color32) -> Color32 {
    if style() == Style::Solid {
        c
    } else {
        c.gamma_multiply(0.62)
    }
}

/// 磁贴的底色
fn tile_ink(icon: Icon, tint: Tint, p: Pal) -> Ink {
    match tint {
        Tint::Fixed(c) => Ink::Solid(c),
        _ => {
            let hue = def_of(icon).hue;
            match p {
                Pal::Theme => Ink::Solid(crate::theme::ACCENT()),
                Pal::Multi => Ink::Solid(if hue == 0 { crate::theme::ACCENT() } else { tile_hue(rgb(hue)) }),
                Pal::Neon | Pal::Sunset => {
                    let (a, b) = gradient(p);
                    Ink::Grad(a, b)
                }
                Pal::Mono => Ink::Solid(if crate::theme::is_light() { rgb(0x52525B) } else { rgb(0x3A3A40) }),
                Pal::Custom => Ink::Solid(custom()),
            }
        }
    }
}
/// 磁贴底色上要放白色图标：太亮的颜色压暗一点
fn tile_hue(c: Color32) -> Color32 {
    let l = 0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32;
    if l > 165.0 {
        let k = 165.0 / l;
        Color32::from_rgb((c.r() as f32 * k) as u8, (c.g() as f32 * k) as u8, (c.b() as f32 * k) as u8)
    } else {
        c
    }
}

// ---------------------------------------------------------------- 画成蒙版

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Kind {
    Line,
    Duo,
    Solid,
    /// 磁贴里的白色图标（缩小一圈、线宽 2）
    TileGlyph,
}

/// 一个图标在某个像素尺寸下的两张蒙版
#[derive(Clone)]
struct Masks {
    body: Option<egui::TextureHandle>,
    line: egui::TextureHandle,
    /// 实体面 + 线条合在一张（给 egui 的按钮、菜单用，只能单色）
    both: egui::TextureHandle,
}

#[derive(Default)]
struct Cache {
    icons: HashMap<(Icon, u32, Kind), Masks>,
    plates: HashMap<u32, egui::TextureHandle>,
}

fn cache(ctx: &egui::Context) -> Arc<Mutex<Cache>> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Cache>>>(egui::Id::NULL.with("voc-icon-cache")).clone())
}

fn ts_path(d: &str) -> Option<tiny_skia::Path> {
    if d.is_empty() {
        return None;
    }
    let bez = kurbo::BezPath::from_svg(d).ok()?;
    let mut pb = tiny_skia::PathBuilder::new();
    for el in bez.elements() {
        match *el {
            kurbo::PathEl::MoveTo(p) => pb.move_to(p.x as f32, p.y as f32),
            kurbo::PathEl::LineTo(p) => pb.line_to(p.x as f32, p.y as f32),
            kurbo::PathEl::QuadTo(a, b) => pb.quad_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32),
            kurbo::PathEl::CurveTo(a, b, c) => pb.cubic_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32, c.x as f32, c.y as f32),
            kurbo::PathEl::ClosePath => pb.close(),
        }
    }
    pb.finish()
}

const SLASH: &str = "M4.25 4.25l15.5 15.5";

/// 画出 (实体面, 线条) 两张预乘的白色 RGBA
fn render(icon: Icon, px: u32, kind: Kind) -> (Option<Vec<u8>>, Vec<u8>) {
    use tiny_skia::{BlendMode, FillRule, LineCap, LineJoin, Paint, Pixmap, Stroke, Transform};
    let d = def_of(icon);
    let s = px as f32 / 24.0;
    let ts = match kind {
        Kind::TileGlyph => Transform::from_row(s * 0.617, 0.0, 0.0, s * 0.617, s * 4.6, s * 4.6),
        _ => Transform::from_scale(s, s),
    };
    let unit = if kind == Kind::TileGlyph { s * 0.617 } else { s };
    // 线宽（图标坐标）：小尺寸时保证至少 1.25 像素
    let sw = if kind == Kind::TileGlyph { 2.0f32 } else { 1.75f32 }.max(1.25 / unit);
    let paint = |a: f32| {
        let mut p = Paint::default();
        p.set_color_rgba8(255, 255, 255, (a * 255.0).round() as u8);
        p.anti_alias = true;
        p
    };
    let clear = {
        let mut p = Paint::default();
        p.blend_mode = BlendMode::Clear;
        p.anti_alias = true;
        p
    };
    let stroke = |w: f32| Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    let (o, f, det, slash) = (ts_path(d.o), ts_path(d.f), ts_path(d.d), if d.x { ts_path(SLASH) } else { None });
    let det_w = if d.d.contains(".01") { sw * 1.35 } else { sw };
    let body_a = match kind {
        Kind::Line => 0.0,
        Kind::Duo => 0.36,
        Kind::Solid => 1.0,
        Kind::TileGlyph => 0.3,
    };
    let Some(mut line) = Pixmap::new(px, px) else { return (None, vec![0; (px * px * 4) as usize]) };
    let mut body = if body_a > 0.0 { f.as_ref().and_then(|_| Pixmap::new(px, px)) } else { None };
    if let (Some(b), Some(f)) = (body.as_mut(), f.as_ref()) {
        b.fill_path(f, &paint(body_a), FillRule::EvenOdd, ts, None);
    }
    if let Some(o) = &o {
        // 只有圆点的图标（更多 ···）点画大一点，小尺寸也看得见
        let dots_only = d.o.split('M').filter(|x| !x.trim().is_empty()).all(|x| x.contains(".01"));
        line.stroke_path(o, &paint(1.0), &stroke(if dots_only { sw * 1.6 } else { sw }), ts, None);
    }
    if let Some(det) = &det {
        if kind == Kind::Solid {
            // 实心：细节挖空
            if let Some(b) = body.as_mut() {
                b.stroke_path(det, &clear, &stroke(det_w), ts, None);
            }
            line.stroke_path(det, &clear, &stroke(det_w), ts, None);
        } else {
            line.stroke_path(det, &paint(1.0), &stroke(det_w), ts, None);
        }
    }
    if let Some(sl) = &slash {
        // 「关」：先挖一道宽缝，再画细斜线
        if let Some(b) = body.as_mut() {
            b.stroke_path(sl, &clear, &stroke(sw + 3.2), ts, None);
        }
        line.stroke_path(sl, &clear, &stroke(sw + 3.2), ts, None);
        line.stroke_path(sl, &paint(1.0), &stroke(sw), ts, None);
    }
    (body.map(|b| b.data().to_vec()), line.data().to_vec())
}

/// 磁贴底板（圆角方块）
fn render_plate(px: u32) -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(px, px).expect("plate");
    let r = px as f64 * 6.5 / 24.0;
    let rr = kurbo::RoundedRect::new(0.0, 0.0, px as f64, px as f64, r);
    let mut pb = tiny_skia::PathBuilder::new();
    use kurbo::Shape;
    for el in rr.path_elements(0.1) {
        match el {
            kurbo::PathEl::MoveTo(p) => pb.move_to(p.x as f32, p.y as f32),
            kurbo::PathEl::LineTo(p) => pb.line_to(p.x as f32, p.y as f32),
            kurbo::PathEl::QuadTo(a, b) => pb.quad_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32),
            kurbo::PathEl::CurveTo(a, b, c) => pb.cubic_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32, c.x as f32, c.y as f32),
            kurbo::PathEl::ClosePath => pb.close(),
        }
    }
    if let Some(path) = pb.finish() {
        let mut p = tiny_skia::Paint::default();
        p.set_color_rgba8(255, 255, 255, 255);
        p.anti_alias = true;
        pm.fill_path(&path, &p, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    }
    pm.data().to_vec()
}

fn tex(ctx: &egui::Context, name: String, px: u32, rgba: &[u8]) -> egui::TextureHandle {
    ctx.load_texture(name, egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], rgba), egui::TextureOptions::LINEAR)
}

fn masks(ctx: &egui::Context, icon: Icon, px: u32, kind: Kind) -> Masks {
    let c = cache(ctx);
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = c.icons.get(&(icon, px, kind)) {
        return m.clone();
    }
    let (body, line) = render(icon, px, kind);
    // 合成一张：线条盖在实体面上（预乘 alpha 的 over）
    let both: Vec<u8> = match &body {
        Some(b) => b.iter().zip(line.iter()).map(|(&b, &l)| l.saturating_add(((b as u32 * (255 - l as u32)) / 255) as u8)).collect(),
        None => line.clone(),
    };
    let name = format!("icon-{icon:?}-{px}-{kind:?}");
    let m = Masks {
        body: body.as_ref().map(|b| tex(ctx, format!("{name}-b"), px, b)),
        line: tex(ctx, format!("{name}-l"), px, &line),
        both: tex(ctx, format!("{name}-a"), px, &both),
    };
    if c.icons.len() > 4000 {
        c.icons.clear();
    }
    c.icons.insert((icon, px, kind), m.clone());
    m
}

fn plate(ctx: &egui::Context, px: u32) -> egui::TextureHandle {
    let c = cache(ctx);
    let mut c = c.lock().unwrap_or_else(|e| e.into_inner());
    c.plates.entry(px).or_insert_with(|| tex(ctx, format!("icon-plate-{px}"), px, &render_plate(px))).clone()
}

/// 在 rect 里放一个正方形图标：边长取短边，对齐到整像素（不糊）
fn snap(ctx: &egui::Context, rect: Rect) -> (Rect, u32) {
    let ppp = ctx.pixels_per_point();
    let side = rect.width().min(rect.height());
    let px = (side * ppp).round().max(4.0) as u32;
    let sz = px as f32 / ppp;
    let x = ((rect.center().x * ppp) - px as f32 / 2.0).round() / ppp;
    let y = ((rect.center().y * ppp) - px as f32 / 2.0).round() / ppp;
    (Rect::from_min_size(Pos2::new(x, y), egui::vec2(sz, sz)), px)
}

/// 画一张蒙版：四个顶点着色（渐变 = 左上一种颜色、右下另一种）
fn quad(p: &egui::Painter, r: Rect, tex: egui::TextureId, ink: Ink) {
    let (a, b) = match ink {
        Ink::Solid(c) => (c, c),
        Ink::Grad(a, b) => (a, b),
    };
    let m = lerp(a, b, 0.5);
    let mut mesh = egui::Mesh::with_texture(tex);
    let v = |pos: Pos2, u: f32, w: f32, color: Color32| egui::epaint::Vertex { pos, uv: Pos2::new(u, w), color };
    mesh.vertices.push(v(r.left_top(), 0.0, 0.0, a));
    mesh.vertices.push(v(r.right_top(), 1.0, 0.0, m));
    mesh.vertices.push(v(r.left_bottom(), 0.0, 1.0, m));
    mesh.vertices.push(v(r.right_bottom(), 1.0, 1.0, b));
    mesh.indices.extend_from_slice(&[0, 1, 2, 2, 1, 3]);
    p.add(egui::Shape::mesh(mesh));
}

fn kind_of(s: Style) -> Kind {
    match s {
        Style::Line => Kind::Line,
        Style::Solid => Kind::Solid,
        _ => Kind::Duo,
    }
}

/// 图标该放在什么位置：普通位置磁贴样式按双色画；按钮位按用户选的样式；导航位一律磁贴
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Inline,
    Button,
    Tile,
}

/// 画图标（第 99-1 项）
pub fn paint_with(p: &egui::Painter, rect: Rect, icon: Icon, tint: Tint, slot: Slot) {
    paint_as(p, rect, icon, tint, slot, style(), pal());
}

/// 按指定的样式和配色画（设置页里的预览用）
pub fn paint_as(p: &egui::Painter, rect: Rect, icon: Icon, tint: Tint, slot: Slot, st: Style, pl: Pal) {
    let ctx = p.ctx().clone();
    let (r, px) = snap(&ctx, rect);
    let tile = slot == Slot::Tile || (slot == Slot::Button && st == Style::Tile);
    if tile && px >= 14 {
        let mut bg = tile_ink(icon, tint, pl);
        if let Tint::Fixed(c) = tint {
            // 白色固定色（彩色按钮上）就别再画白底板
            if c == Color32::WHITE {
                bg = Ink::Solid(Color32::from_white_alpha(46));
            }
        }
        draw_tile(p, &ctx, r, px, icon, bg);
        return;
    }
    let kind = kind_of(st);
    let (line, body) = inks_in(icon, tint, pl);
    let m = masks(&ctx, icon, px, kind);
    if let Some(b) = &m.body {
        quad(p, r, b.id(), body);
    }
    quad(p, r, m.line.id(), line);
}

fn draw_tile(p: &egui::Painter, ctx: &egui::Context, r: Rect, px: u32, icon: Icon, bg: Ink) {
    let plate_tex = plate(ctx, px);
    quad(p, r, plate_tex.id(), bg);
    let m = masks(ctx, icon, px, Kind::TileGlyph);
    if let Some(b) = &m.body {
        quad(p, r, b.id(), Ink::Solid(Color32::WHITE));
    }
    quad(p, r, m.line.id(), Ink::Solid(Color32::WHITE));
}

/// 设置页目录的图标：平时跟文字一个颜色；用户选了彩色配色时按配色上色
pub fn paint_nav(p: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    paint_with(p, rect, icon, Tint::Auto(color), if style() == Style::Tile { Slot::Tile } else { Slot::Inline });
}

/// 兼容旧接口：颜色自动判断上色方式（见 tint_of）
pub fn paint(p: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    paint_with(p, rect, icon, tint_of(color), Slot::Inline);
}

/// 占一块地方画图标
pub fn show(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    paint(ui.painter(), rect, icon, color);
    resp
}

/// 给 egui 自带的按钮、菜单用的图标图片（只能单色：渐变取中间色）
pub fn image(ctx: &egui::Context, icon: Icon, size: f32, color: Color32) -> egui::Image<'static> {
    let ppp = ctx.pixels_per_point();
    let px = (size * ppp).round().max(4.0) as u32;
    let m = masks(ctx, icon, px, kind_of(style()));
    let (line, _) = inks(icon, tint_of(color));
    egui::Image::from_texture(egui::load::SizedTexture::new(m.both.id(), egui::vec2(size, size))).tint(line.mid())
}

/// 深色画面上的白图标（不跟着图标配色变）
pub fn image_white(ctx: &egui::Context, icon: Icon, size: f32) -> egui::Image<'static> {
    let px = (size * ctx.pixels_per_point()).round().max(4.0) as u32;
    let m = masks(ctx, icon, px, kind_of(style()));
    egui::Image::from_texture(egui::load::SizedTexture::new(m.both.id(), egui::vec2(size, size))).tint(Color32::WHITE)
}

/// 菜单里的一项：图标 + 文字
pub fn item(ui: &mut egui::Ui, icon: Icon, text: impl Into<egui::WidgetText>) -> egui::Response {
    let img = image(ui.ctx(), icon, 16.0, crate::theme::TEXT_DIM());
    ui.add(egui::Button::image_and_text(img, text))
}

/// 同上，固定颜色（例如红色的「删除」）
pub fn item_colored(ui: &mut egui::Ui, icon: Icon, text: &str, color: Color32) -> egui::Response {
    let img = image(ui.ctx(), icon, 16.0, color);
    ui.add(egui::Button::image_and_text(img, egui::RichText::new(text).color(color)))
}

/// 一行文字前面带个小图标（标签、提示）。size = 字号，图标比字大一点
pub fn label(ui: &mut egui::Ui, icon: Icon, text: impl Into<egui::RichText>, size: f32, color: Color32) -> egui::Response {
    let rt: egui::RichText = text.into();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        show(ui, icon, size + 2.0, color);
        ui.label(rt.size(size).color(color))
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_icons_parse_and_stay_in_box() {
        for i in ALL {
            let d = def_of(i);
            for s in [d.o, d.f, d.d] {
                if s.is_empty() {
                    continue;
                }
                let p = ts_path(s).unwrap_or_else(|| panic!("{i:?} 解析失败：{s}"));
                let b = p.bounds();
                assert!(b.left() >= 1.5 && b.top() >= 1.5 && b.right() <= 22.5 && b.bottom() <= 22.5, "{i:?} 超出边界：{b:?}");
            }
            assert!(!d.o.is_empty(), "{i:?} 没有外框线");
        }
    }

    #[test]
    fn all_variants_list_every_icon_once() {
        let mut seen = std::collections::HashSet::new();
        for i in ALL {
            assert!(seen.insert(i), "{i:?} 重复");
        }
    }

    #[test]
    fn masks_have_ink_and_off_has_gap() {
        let mut empty = Vec::new();
        for i in ALL {
            for k in [Kind::Line, Kind::Duo, Kind::Solid, Kind::TileGlyph] {
                let (body, line) = render(i, 24, k);
                let ink = |v: &[u8]| v.chunks(4).map(|p| p[3] as u32).max().unwrap_or(0);
                if ink(&line).max(body.as_deref().map(ink).unwrap_or(0)) < 128 {
                    empty.push(format!("{i:?}/{k:?}={}", ink(&line)));
                }
            }
        }
        assert!(empty.is_empty(), "画出来是空的：{empty:?}");
        // 闭麦的斜线中间有缝：缝里（斜线旁边）没有线条
        let (_, plain) = render(Icon::Mic, 48, Kind::Line);
        let (_, off) = render(Icon::MicOff, 48, Kind::Line);
        let at = |v: &[u8], x: usize, y: usize| v[(y * 48 + x) * 4 + 3];
        // 话筒右边框和斜线交叉附近：原图有线，关的版本被挖开
        let hits = (0..48).flat_map(|y| (0..48).map(move |x| (x, y))).filter(|&(x, y)| at(&plain, x, y) > 200 && at(&off, x, y) < 40).count();
        assert!(hits > 4, "斜线没有挖开缝：{hits}");
    }

    #[test]
    fn solid_style_knocks_out_details() {
        // 实心的屏幕图标：中间的箭头是挖空的
        let (b, _) = render(Icon::Screen, 48, Kind::Solid);
        let b = b.expect("实体面");
        let a = |x: usize, y: usize| b[(y * 48 + x) * 4 + 3];
        assert!(a(24, 18) < 60, "箭头没挖空");
        assert!(a(10, 12) > 200, "屏幕不是实心");
    }
}
