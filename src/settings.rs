// Settings window (Windows 11 style, GDI+ drawing)
use super::*;
use std::ffi::c_void;
use windows_sys::Win32::Graphics::GdiPlus::{
    GdipAddPathArc, GdipAddPathLine, GdipStartPathFigure, GdipClosePathFigure, GdipCreateFromHDC, GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill,
    GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDrawPath, GdipFillEllipse, GdipFillPath,
    GdipSetClipRectI, GdipSetSmoothingMode, GdiplusStartup, GdiplusStartupInput, GdiplusStartupOutput,
    GpBrush, GpGraphics, GpPath, GpPen, GpSolidFill,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;

type R = (i32, i32, i32, i32); // x, y, w, h

const T_RELOAD: usize = 1;
const T_ERR: usize = 2;
const T_SIZE: usize = 3;
const T_FRAME: usize = 4;
const PAGES: usize = 6;
const ANIM_KEYS: [&str; 3] = ["animate_windows", "animate_workspaces", "animate_overview"];
const ICONS: [char; PAGES] = ['\u{E713}', '\u{E765}', '\u{E771}', '\u{E71D}', '\u{E733}', '\u{E946}'];

fn page_name(i: usize) -> &'static str {
    match i {
        0 => t("General", "Общие"),
        1 => t("Key bindings", "Сочетания клавиш"),
        2 => t("Appearance", "Оформление"),
        3 => t("Program rules", "Правила программ"),
        4 => t("Exclusions", "Исключения"),
        _ => t("About", "О программе"),
    }
}

// ---------- colors ----------
fn cr(c: u32) -> u32 {
    ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)
}
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let f = |s: u32| -> u32 {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        ((x + (y - x) * t).round() as u32).min(255) << s
    };
    f(16) | f(8) | f(0)
}
fn lumi(c: u32) -> f32 {
    0.299 * ((c >> 16) & 255) as f32 + 0.587 * ((c >> 8) & 255) as f32 + 0.114 * (c & 255) as f32
}
fn hex_of(c: u32) -> String {
    format!("{:06X}", c & 0xFFFFFF)
}

#[derive(Clone, Copy)]
struct Pal {
    bg: u32, card: u32, stroke: u32, text: u32, sub: u32, accent: u32, on_acc: u32,
    ctl: u32, ctl_h: u32, ctl_s: u32, inp: u32, sel: u32, hov: u32, err: u32, fly: u32,
}
fn pal(light: bool, acc: u32) -> Pal {
    if light {
        let a = mix(acc, 0x000000, 0.1);
        Pal { bg: 0xF3F3F3, card: 0xFBFBFB, stroke: 0xE5E5E5, text: 0x1A1A1A, sub: 0x616161, accent: a,
              on_acc: if lumi(a) > 150.0 { 0 } else { 0xFFFFFF }, ctl: 0xFDFDFD, ctl_h: 0xF5F5F5, ctl_s: 0xD6D6D6,
              inp: 0xFFFFFF, sel: 0xE6E6E6, hov: 0xEBEBEB, err: 0xC42B1C, fly: 0xFCFCFC }
    } else {
        let a = mix(acc, 0xFFFFFF, 0.3);
        Pal { bg: 0x202020, card: 0x2B2B2B, stroke: 0x363636, text: 0xFFFFFF, sub: 0xC5C5C5, accent: a,
              on_acc: if lumi(a) > 150.0 { 0 } else { 0xFFFFFF }, ctl: 0x383838, ctl_h: 0x414141, ctl_s: 0x484848,
              inp: 0x303030, sel: 0x2F2F2F, hov: 0x2A2A2A, err: 0xFF99A4, fly: 0x2C2C2C }
    }
}

fn hsv2rgb(h: f32, s: f32, v: f32) -> u32 {
    let h = h.rem_euclid(360.0) / 60.0;
    let (i, f) = (h.floor() as i32, h - h.floor());
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i { 0 => (v, t, p), 1 => (q, v, p), 2 => (p, v, t), 3 => (p, q, v), 4 => (t, p, v), _ => (v, p, q) };
    (((r * 255.0).round() as u32) << 16) | (((g * 255.0).round() as u32) << 8) | ((b * 255.0).round() as u32)
}
fn rgb2hsv(c: u32) -> [f32; 3] {
    let (r, g, b) = (((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    let h = if d == 0.0 { 0.0 } else if mx == r { 60.0 * ((g - b) / d).rem_euclid(6.0) } else if mx == g { 60.0 * ((b - r) / d + 2.0) } else { 60.0 * ((r - g) / d + 4.0) };
    [h, if mx == 0.0 { 0.0 } else { d / mx }, mx]
}

// ---------- GDI+ helpers ----------
static mut GDIP: usize = 0;
unsafe fn gdip_init() {
    if GDIP == 0 {
        let inp = GdiplusStartupInput { GdiplusVersion: 1, DebugEventCallback: 0, SuppressBackgroundThread: 0, SuppressExternalCodecs: 0 };
        let mut out: GdiplusStartupOutput = zeroed();
        GdiplusStartup(&mut GDIP, &inp, &mut out);
    }
}
unsafe fn brush(c: u32, a: u8) -> *mut GpBrush {
    let mut b: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(((a as u32) << 24) | (c & 0xFFFFFF), &mut b);
    b as *mut GpBrush
}
unsafe fn rpath(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
    let mut p: *mut GpPath = null_mut();
    GdipCreatePath(0, &mut p);
    let r = r.min(w / 2.0).min(h / 2.0);
    let d = (r * 2.0).max(0.01);
    GdipAddPathArc(p, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(p, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(p, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(p);
    p
}
unsafe fn fill_rr(g: *mut GpGraphics, r: R, rad: i32, c: u32, a: u8) {
    let p = rpath(r.0 as f32, r.1 as f32, r.2 as f32, r.3 as f32, rad as f32);
    let b = brush(c, a);
    GdipFillPath(g, b, p);
    GdipDeleteBrush(b);
    GdipDeletePath(p);
}
unsafe fn stroke_rr(g: *mut GpGraphics, r: R, rad: i32, c: u32, a: u8, wd: f32) {
    let p = rpath(r.0 as f32 + 0.5, r.1 as f32 + 0.5, r.2 as f32 - 1.0, r.3 as f32 - 1.0, rad as f32);
    let mut pen: *mut GpPen = null_mut();
    GdipCreatePen1(((a as u32) << 24) | (c & 0xFFFFFF), wd, 2, &mut pen);
    GdipDrawPath(g, pen, p);
    GdipDeletePen(pen);
    GdipDeletePath(p);
}
unsafe fn fill_ell(g: *mut GpGraphics, r: R, c: u32, a: u8) {
    let b = brush(c, a);
    GdipFillEllipse(g, b, r.0 as f32, r.1 as f32, r.2 as f32, r.3 as f32);
    GdipDeleteBrush(b);
}
// the one reset icon: open circle running counterclockwise into an L-shaped arrowhead
unsafe fn reset_icon(g: *mut GpGraphics, r: R, c: u32, k: f32) {
    let (cx, cy) = (r.0 as f32 + r.2 as f32 / 2.0, r.1 as f32 + r.3 as f32 / 2.0);
    let rad = 5.0 * k;
    let (ax, ay) = (cx - 0.8 * rad, cy - 0.6 * rad); // point of the circle at 217 degrees
    let mut p: *mut GpPath = null_mut();
    GdipCreatePath(0, &mut p);
    GdipAddPathArc(p, cx - rad, cy - rad, 2.0 * rad, 2.0 * rad, 217.0, 328.0);
    GdipStartPathFigure(p);
    GdipAddPathLine(p, ax, ay - 3.2 * k, ax, ay);
    GdipAddPathLine(p, ax, ay, ax + 3.2 * k, ay);
    let mut pen = null_mut();
    GdipCreatePen1(0xFF00_0000 | (c & 0xFFFFFF), 1.3 * k, 2, &mut pen);
    GdipDrawPath(g, pen, p);
    GdipDeletePen(pen);
    GdipDeletePath(p);
}
unsafe fn frect(dc: HDC, r: R, c: u32) {
    let b = CreateSolidBrush(cr(c));
    let rc = RECT { left: r.0, top: r.1, right: r.0 + r.2, bottom: r.1 + r.3 };
    FillRect(dc, &rc, b);
    DeleteObject(b);
}
static mut MIRRORED: bool = false;
unsafe fn txt(dc: HDC, f: HFONT, c: u32, r: R, s: &str, mut fl: u32) {
    SelectObject(dc, f);
    SetTextColor(dc, cr(c));
    SetBkMode(dc, 1);
    let v: Vec<u16> = s.encode_utf16().collect();
    if v.is_empty() {
        return; // DrawTextW crashes on an empty string with a dangling pointer
    }
    let mut rc = RECT { left: r.0, top: r.1, right: r.0 + r.2, bottom: r.1 + r.3 };
    if MIRRORED {
        // flip the text once more around its own box, so the window mirroring leaves it readable
        SetGraphicsMode(dc, GM_ADVANCED);
        let flip = XFORM { eM11: -1.0, eM12: 0.0, eM21: 0.0, eM22: 1.0, eDx: (2 * r.0 + r.2) as f32, eDy: 0.0 };
        SetWorldTransform(dc, &flip);
        if fl & DT_CENTER == 0 {
            fl ^= DT_RIGHT;
        }
        if rtl_lang() {
            fl |= DT_RTLREADING;
        }
    }
    DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut rc, fl | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    if MIRRORED {
        ModifyWorldTransform(dc, null(), MWT_IDENTITY);
        SetGraphicsMode(dc, GM_COMPATIBLE);
    }
}
unsafe fn mkfont(px: i32, weight: i32, face: &str) -> HFONT {
    CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, w(face).as_ptr())
}
fn inside(r: R, x: i32, y: i32) -> bool {
    x >= r.0 && y >= r.1 && x < r.0 + r.2 && y < r.1 + r.3
}

// ---------- ini ----------
static mut TMP: Vec<u16> = Vec::new();
unsafe fn tmp_ini() -> Vec<u16> {
    TMP.clone()
}
unsafe fn ini_write(sec: &str, key: &str, val: &str) {
    WritePrivateProfileStringW(w(sec).as_ptr(), w(key).as_ptr(), w(val).as_ptr(), TMP.as_ptr());
    if !UI.is_null() { ui().mark_dirty(); }
}
unsafe fn ini_del(sec: &str, key: &str) {
    WritePrivateProfileStringW(w(sec).as_ptr(), w(key).as_ptr(), null(), TMP.as_ptr());
    if !UI.is_null() { ui().mark_dirty(); }
}

// ---------- first run ----------
pub unsafe fn first_run() -> bool {
    let mut k: HKEY = null_mut();
    if RegOpenKeyExW(HKEY_CURRENT_USER, w("Software\\NiriWin").as_ptr(), 0, KEY_READ, &mut k) == 0 {
        let r = RegQueryValueExW(k, w("SetupDone").as_ptr(), null(), null_mut(), null_mut(), null_mut()) != 0;
        RegCloseKey(k);
        r
    } else {
        true
    }
}
unsafe fn mark_done() {
    let mut k: HKEY = null_mut();
    if RegCreateKeyExW(HKEY_CURRENT_USER, w("Software\\NiriWin").as_ptr(), 0, null(), 0, KEY_SET_VALUE, null(), &mut k, null_mut()) == 0 {
        let v: u32 = 1;
        RegSetValueExW(k, w("SetupDone").as_ptr(), 0, REG_DWORD, &v as *const u32 as *const u8, 4);
        RegCloseKey(k);
    }
}

// ---------- hotkey helpers ----------
fn vk_name(vk: u32) -> Option<String> {
    Some(match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x25 => "Left".into(), 0x26 => "Up".into(), 0x27 => "Right".into(), 0x28 => "Down".into(),
        0x24 => "Home".into(), 0x23 => "End".into(), 0x21 => "PageUp".into(), 0x22 => "PageDown".into(),
        0x20 => "Space".into(), 0x0D => "Enter".into(), 0x1B => "Escape".into(), 0x09 => "Tab".into(), 0x08 => "Backspace".into(),
        0x2E => "Delete".into(), 0x2D => "Insert".into(),
        0xBC => "Comma".into(), 0xBE => "Period".into(), 0xBD => "Minus".into(), 0xBB => "Equal".into(),
        0xBA => "Semicolon".into(), 0xBF => "Slash".into(), 0xC0 => "Grave".into(), 0xDB => "LeftBracket".into(),
        0xDD => "RightBracket".into(), 0xDC => "Backslash".into(), 0xDE => "Quote".into(),
        _ => return None,
    })
}
fn key_disp(k: &str) -> String {
    match k.to_ascii_lowercase().as_str() {
        "comma" => ",", "period" => ".", "minus" => "-", "equal" => "=", "semicolon" => ";", "slash" => "/",
        "grave" => "`", "leftbracket" => "[", "rightbracket" => "]", "backslash" => "\\", "quote" => "'",
        _ => return k.to_string(),
    }
    .to_string()
}
pub(crate) fn combo_disp(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    s.split('+').map(|p| key_disp(p.trim())).collect::<Vec<_>>().join(" + ")
}
pub(crate) fn split_combos(v: &str) -> Vec<String> {
    let mut combos: Vec<String> = Vec::new();
    for part in v.split(',') {
        let t = part.trim();
        if let Some(last) = combos.last_mut() {
            if last.ends_with('+') {
                if t.is_empty() {
                    last.push(',');
                    continue;
                }
                last.push(',');
            }
        }
        combos.push(t.to_string());
    }
    combos.retain(|c| !c.is_empty());
    combos
}

// binding context: 0 global hotkeys, 1 overview keys, 2 global mouse, 3 overview mouse
fn ctx(a: usize) -> u8 {
    match a { 64..=68 | 71 | 72 => 1, _ => 0 }
}
fn canon_eq(a: &str, b: &str, _c: u8) -> bool {
    parse_combo(a) == parse_combo(b)
}
pub(crate) fn act_text(i: usize) -> (String, String) {
    let n = |b: usize| i - b + 1;
    let (e, r): (String, String) = match i {
        0 => ("Focus column to the left".into(), "Фокус на колонку слева".into()),
        1 => ("Focus column to the right".into(), "Фокус на колонку справа".into()),
        33 => ("Focus window above in the column".into(), "Фокус на окно выше в колонке".into()),
        34 => ("Focus window below in the column".into(), "Фокус на окно ниже в колонке".into()),
        41 => ("Focus first column".into(), "Фокус на первую колонку".into()),
        42 => ("Focus last column".into(), "Фокус на последнюю колонку".into()),
        2 => ("Swap column with its left neighbor".into(), "Поменять колонку с левым соседом".into()),
        3 => ("Swap column with its right neighbor".into(), "Поменять колонку с правым соседом".into()),
        45 => ("Move window up in the column".into(), "Переместить окно вверх в колонке".into()),
        46 => ("Move window down in the column".into(), "Переместить окно вниз в колонке".into()),
        43 => ("Move window to the very start of the strip".into(), "Переместить окно в самое начало ленты".into()),
        44 => ("Move window to the very end of the strip".into(), "Переместить окно в самый конец ленты".into()),
        35 => ("Expel window from the column into a new column on the left".into(), "Вынести окно из колонки в новую колонку слева".into()),
        36 => ("Expel window from the column into a new column on the right".into(), "Вынести окно из колонки в новую колонку справа".into()),
        37 => ("Pull window into the left column, below its windows".into(), "Втянуть окно в левую колонку, под её окна".into()),
        38 => ("Pull window into the right column, below its windows".into(), "Втянуть окно в правую колонку, под её окна".into()),
        32 => ("Center column on screen".into(), "Центрировать колонку на экране".into()),
        4 => ("Cycle column width presets".into(), "Переключать пресеты ширины колонки".into()),
        26 => ("Cycle window height presets".into(), "Переключать пресеты высоты окна".into()),
        50 => ("Reset window height".into(), "Сбросить высоту окна".into()),
        51 => ("Width +10%".into(), "Ширина +10%".into()),
        52 => ("Width -10%".into(), "Ширина -10%".into()),
        53 => ("Height +10%".into(), "Высота +10%".into()),
        54 => ("Height -10%".into(), "Высота -10%".into()),
        31 => ("Maximize column to full screen width".into(), "Развернуть колонку на всю ширину экрана".into()),
        39 => ("Fullscreen window".into(), "Полноэкранный режим окна".into()),
        40 => ("Fullscreen monitor".into(), "Полноэкранный режим монитора".into()),
        25 => ("Close window".into(), "Закрыть окно".into()),
        24 => ("Minimize window to the taskbar".into(), "Свернуть окно на панель задач".into()),
        5 => ("Toggle floating window".into(), "Плавающее окно вкл/выкл".into()),
        27 => ("Focus monitor to the left".into(), "Фокус на монитор слева".into()),
        28 => ("Focus monitor to the right".into(), "Фокус на монитор справа".into()),
        29 => ("Move window to the left monitor".into(), "Переместить окно на левый монитор".into()),
        30 => ("Move window to the right monitor".into(), "Переместить окно на правый монитор".into()),
        47 => ("Overview".into(), "Обзор".into()),
        6..=14 => (format!("Switch to workspace {}", n(6)), format!("Перейти на рабочую область {}", n(6))),
        15..=23 => (format!("Move window to workspace {}", n(15)), format!("Переместить окно на рабочую область {}", n(15))),
        48 => ("Move current workspace up in the list".into(), "Переместить текущую рабочую область вверх в списке".into()),
        49 => ("Move current workspace down in the list".into(), "Переместить текущую рабочую область вниз в списке".into()),
        55..=63 => (format!("Move current workspace to position {}", n(55)), format!("Переместить текущую рабочую область на позицию {}", n(55))),
        64 => ("Open the selected window".into(), "Открыть выбранное окно".into()),
        65 => ("Select up".into(), "Выбрать вверх".into()),
        66 => ("Select down".into(), "Выбрать вниз".into()),
        67 => ("Select left".into(), "Выбрать влево".into()),
        68 => ("Select right".into(), "Выбрать вправо".into()),
        73 => ("Return the moved window to its place".into(), "Вернуть перемещённое окно на прежнее место".into()),
        69 => ("Tabs in the focused column: on / off".into(), "Вкладки в фокусной колонке: вкл / выкл".into()),
        70 => ("Show the hotkey cheat sheet".into(), "Показать список сочетаний клавиш".into()),
        71 => ("Close the selected window".into(), "Закрыть выбранное окно".into()),
        72 => ("Search windows by title".into(), "Поиск окон по заголовку".into()),
        _ => (act_name(i), act_name(i)),
    };
    (e, r)
}
pub(crate) fn groups() -> Vec<(&'static str, &'static str, Vec<usize>)> {
    vec![
        ("Focus", "Фокус", vec![0, 1, 33, 34, 41, 42]),
        ("Moving", "Перемещение", vec![2, 3, 45, 46, 43, 44, 73]),
        ("Columns", "Колонки", vec![35, 36, 37, 38, 32]),
        ("Size", "Размер", vec![4, 26, 50, 51, 52, 53, 54, 31, 39]),
        ("Window", "Окно", vec![25, 24, 5, 69, 70]),
        ("Monitors", "Мониторы", vec![27, 28, 29, 30]),
        ("Workspaces", "Рабочие области", [(6..=14).collect(), (15..=23).collect(), vec![48, 49], (55..=63).collect()].concat()),
        ("Overview", "Обзор", vec![47, 64, 65, 66, 67, 68, 71, 72]),
    ]
}

// ---------- model ----------
#[derive(Clone, Copy, PartialEq)]
enum V { Text, Int(i32, i32), Flt(f64, f64), List, OptInt(i32, i32) }

#[derive(Clone)]
enum Tag {
    Ini(&'static str, String, V),
    Autostart, Lang, Theme, Curve,
    PillBg, PillFg, PillRevert, BorderCol, PillBgReset, PillFgReset,
    RuleApply, RuleWs(usize), RuleMon(usize), RuleW(usize), RuleH(usize), RuleNob(usize), RuleDel(usize), RuleAdd,
    ExcIn(usize), ExcAdd(usize), ExcBrowse, ExcDel(usize, usize),
    AnimAll, Export, Import, Update,
}

#[derive(Clone)]
enum K {
    Card(String, String, i32),
    Head(String),
    Title(String),
    Lbl(String),
    Toggle(Tag, bool),
    Expand(usize),
    Combo(Tag, Vec<(String, String)>, usize),
    Edit(Tag, HWND, bool),
    Color(Tag, u32),
    Hot(usize, usize),
    Reset(usize),
    ResetC(Tag),
    Btn(Tag, String, char, bool),
}
#[derive(Clone)]
struct It { k: K, r: R }

#[derive(Clone, Default)]
struct RuleUi { orig: String, exe: String, ws: String, mon: String, w: String, h: String, nob: bool }

struct Fly {
    it: usize, r: R, combo: bool, hsv: [f32; 3], hex: HWND, drag: u8, hot: isize,
    sv: Vec<u32>, sv_hue: f32, bar: Vec<u32>, rule: bool, ed: Vec<HWND>, bad: [bool; 5],
}

// a card drawer sliding open or shut: items below `top` move up by the hidden part of `h`
#[derive(Clone, Copy)]
struct Rev { top: i32, h: i32, p: f32, open: bool, bit: usize }

struct Ui {
    hw: HWND, k: f32, light: bool, p: Pal, page: usize, nav_open: bool, scroll: i32, end_y: i32,
    cw_: i32, ch_: i32, items: Vec<It>, hot: isize, down: isize, nav_hot: isize, tracking: bool,
    f_body: HFONT, f_small: HFONT, f_semi: HFONT, f_title: HFONT, f_icon: HFONT, f_icon_s: HFONT,
    inp_brush: HBRUSH, cx: i32, cwid: i32, y: i32, card_ix: usize,
    cap: Option<(usize, usize)>, cap_err: String, fly: Option<Fly>,
    binds: Vec<Vec<String>>, rules: Vec<RuleUi>, exc: [Vec<String>; 2], exc_in: [String; 2],
    building: bool, sb_drag: Option<(i32, i32)>, ready: bool, dirty: bool, auto: Option<bool>, open: u32, q_edit: HWND, query: String,
    scroll_to: i32, scrolling: bool, knobs: Vec<((i32, i32), f32)>, rev: Option<Rev>, tlast: i64,
    bb_dc: HDC, bb_bmp: HBITMAP, bb_gr: *mut GpGraphics, bb_w: i32, bb_h: i32,
}

static mut UI: *mut Ui = null_mut();
fn ui() -> &'static mut Ui {
    unsafe { &mut *UI }
}

fn validate(v: V, s: &str) -> bool {
    let s = s.trim();
    match v {
        V::Text => true,
        V::Int(a, b) => s.parse::<i32>().map(|x| x >= a && x <= b).unwrap_or(false),
        V::OptInt(a, b) => s.is_empty() || s.parse::<i32>().map(|x| x >= a && x <= b).unwrap_or(false),
        V::Flt(a, b) => s.parse::<f64>().map(|x| x >= a && x <= b).unwrap_or(false),
        V::List => {
            let mut n = 0;
            for p in s.split(',') {
                match p.trim().parse::<f64>() {
                    Ok(x) if (0.1..=1.0).contains(&x) => n += 1,
                    _ => return false,
                }
            }
            n > 0
        }
    }
}

fn rule_value(r: &RuleUi) -> String {
    let mut p: Vec<String> = Vec::new();
    if !r.ws.is_empty() { p.push(r.ws.clone()); }
    if !r.w.is_empty() { p.push(format!("{}%", r.w)); }
    if !r.mon.is_empty() { p.push(format!("monitor:{}", r.mon)); }
    if !r.h.is_empty() { p.push(format!("height:{}%", r.h)); }
    if r.nob { p.push("no_border".into()); }
    p.join(", ")
}

impl Ui {
    fn new() -> Ui {
        let z: HFONT = null_mut();
        Ui {
            hw: null_mut(), k: 1.0, light: false, p: pal(false, 0x0078D4), page: 0, nav_open: true, scroll: 0, end_y: 0,
            cw_: 1000, ch_: 700, items: Vec::new(), hot: -1, down: -1, nav_hot: -1, tracking: false,
            f_body: z, f_small: z, f_semi: z, f_title: z, f_icon: z, f_icon_s: z, inp_brush: null_mut(),
            cx: 0, cwid: 0, y: 0, card_ix: 0, cap: None, cap_err: String::new(), fly: None,
            binds: Vec::new(), rules: Vec::new(), exc: [Vec::new(), Vec::new()], exc_in: [String::new(), String::new()],
            building: false, sb_drag: None, ready: false, dirty: false, auto: None, open: 0, q_edit: null_mut(), query: String::new(), scroll_to: 0, scrolling: false, knobs: Vec::new(), rev: None, tlast: 0,
            bb_dc: null_mut(), bb_bmp: null_mut(), bb_gr: null_mut(), bb_w: 0, bb_h: 0,
        }
    }
    fn s(&self, v: i32) -> i32 {
        (v as f32 * self.k).round() as i32
    }
    fn nav_w(&self) -> i32 {
        if self.nav_open && self.cw_ >= self.s(760) { self.s(248) } else { self.s(56) }
    }
    fn hdr(&self) -> i32 {
        // search results have no heading, so their cards start higher
        self.s(if self.query.is_empty() { 116 } else { 56 })
    }
    // own minimize / maximize / close buttons: the search box lives in the title bar
    fn cap_rect(&self, i: i32) -> R {
        (self.cw_ - self.s(46) * (3 - i), 0, self.s(46), self.s(40))
    }
    fn cap_hit(&self, x: i32, y: i32) -> i32 {
        (0..3).find(|&i| inside(self.cap_rect(i), x, y)).unwrap_or(-1)
    }
    fn ham_rect(&self) -> R {
        (self.s(6), self.s(66), self.s(44), self.s(40))
    }
    // "reset to defaults" arrow at the right end of the page title
    fn reset_rect(&self) -> R {
        // no reset on the About page: an off-screen rect is neither drawn nor clickable
        if self.page == PAGES - 1 || !self.query.is_empty() {
            return (-100, -100, 0, 0);
        }
        (self.cx + self.cwid - self.s(40), self.s(66), self.s(40), self.s(40))
    }
    fn nav_rect(&self, i: usize) -> R {
        (self.s(6), self.s(116) + i as i32 * self.s(44), self.nav_w() - self.s(12), self.s(40))
    }

    unsafe fn init(&mut self, hw: HWND) {
        self.hw = hw;
        let dpi = GetDpiForWindow(hw);
        self.k = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        self.make_fonts();
        self.refresh_theme(true);
        self.page = 0;
    }
    unsafe fn make_fonts(&mut self) {
        for f in [self.f_body, self.f_small, self.f_semi, self.f_title, self.f_icon, self.f_icon_s] {
            if !f.is_null() { DeleteObject(f); }
        }
        let dc = GetDC(self.hw);
        let f = mkfont(16, 400, "Segoe Fluent Icons");
        let old = SelectObject(dc, f);
        let mut b = [0u16; 64];
        GetTextFaceW(dc, 64, b.as_mut_ptr());
        SelectObject(dc, old);
        DeleteObject(f);
        ReleaseDC(self.hw, dc);
        let face = if from_w(&b) == "Segoe Fluent Icons" { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
        let s = |v: i32| (v as f32 * self.k).round() as i32;
        self.f_body = mkfont(s(14), 400, "Segoe UI");
        self.f_small = mkfont(s(12), 400, "Segoe UI");
        self.f_semi = mkfont(s(14), 600, "Segoe UI");
        self.f_title = mkfont(s(28), 600, "Segoe UI");
        self.f_icon = mkfont(s(16), 400, face);
        self.f_icon_s = mkfont(s(12), 400, face);
    }
    unsafe fn refresh_theme(&mut self, force: bool) {
        let light = system_light();
        if !force && light == self.light {
            return;
        }
        self.light = light;
        let mut col: u32 = 0;
        let mut opaque: BOOL = 0;
        let acc = if DwmGetColorizationColor(&mut col, &mut opaque) == 0 { col & 0xFFFFFF } else { 0x0078D4 };
        self.p = pal(light, acc);
        if !self.inp_brush.is_null() { DeleteObject(self.inp_brush); }
        self.inp_brush = CreateSolidBrush(cr(self.p.inp));
        let dark: i32 = if light { 0 } else { 1 };
        DwmSetWindowAttribute(self.hw, 20, &dark as *const i32 as *const c_void, 4);
        let c1: u32 = cr(self.p.bg); // title bar blends into the window
        DwmSetWindowAttribute(self.hw, 35, &c1 as *const u32 as *const c_void, 4);
        let c2: u32 = cr(self.p.text);
        DwmSetWindowAttribute(self.hw, 36, &c2 as *const u32 as *const c_void, 4);
        InvalidateRect(self.hw, null(), 0);
    }

    // a mirrored window flips drawing and mouse coordinates by itself; txt() keeps the letters readable
    unsafe fn apply_mirror(&mut self) {
        let on = rtl_lang(); // follows the interface language
        if on == MIRRORED {
            return;
        }
        MIRRORED = on;
        self.free_bb();
        let ex = GetWindowLongW(self.hw, GWL_EXSTYLE);
        let ex = if on { ex | WS_EX_LAYOUTRTL as i32 } else { ex & !(WS_EX_LAYOUTRTL as i32) };
        SetWindowLongW(self.hw, GWL_EXSTYLE, ex);
        if !self.q_edit.is_null() {
            DestroyWindow(self.q_edit);
            self.q_edit = null_mut();
            self.query.clear();
        }
        SetWindowPos(self.hw, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
    }

    // ----- layout builders -----
    unsafe fn rebuild(&mut self) {
        self.building = true;
        self.apply_mirror();
        self.rev = None;
        self.scrolling = false;
        self.close_fly();
        for it in &self.items {
            if let K::Edit(_, h, _) = &it.k { DestroyWindow(*h); }
        }
        self.items.clear();
        self.hot = -1;
        self.down = -1;
        let nw = self.nav_w();
        let pad = self.s(36);
        
        self.cwid = (self.cw_ - nw - 2 * pad).clamp(self.s(320), self.s(940));
        self.cx = nw + ((self.cw_ - nw - self.cwid) / 2).max(pad); // centered column
        self.y = self.hdr() + self.s(4);
        self.place_search();
        if self.query.is_empty() {
            self.build_page(self.page);
        } else {
            self.build_search();
        }
        self.end_y = self.y;
        self.clamp_scroll();
        self.layout_edits();
        self.building = false;
        InvalidateRect(self.hw, null(), 0);
    }
    fn max_scroll(&self) -> i32 {
        (self.end_y + self.s(100) - self.ch_).max(0)
    }
    fn clamp_scroll(&mut self) {
        self.scroll = self.scroll.clamp(0, self.max_scroll());
    }
    unsafe fn load_page(&mut self, p: usize) {
        let ini = tmp_ini();
        match p {
            1 => {
                self.binds.clear();
                for i in 0..A_TOTAL {
                    let mut v = split_combos(&gp_str(act_sec(i), &act_name(i), &act_def(i), &ini));
                    while v.len() < 2 { v.push(String::new()); }
                    self.binds.push(v);
                }
            }
            3 => {
                self.rules.clear();
                let pc = |f: f64| if f > 0.0 { ((f * 100.0).round() as i32).to_string() } else { String::new() };
                let nz = |n: usize| if n > 0 { n.to_string() } else { String::new() };
                for (exe, v) in rules::read_section("rules", &TMP) {
                    let (r, _) = rules::parse(&exe, &v);
                    self.rules.push(RuleUi { orig: exe.clone(), exe, ws: nz(r.ws), mon: nz(r.mon), w: pc(r.width), h: pc(r.height), nob: r.nob });
                }
            }
            4 => {
                for (i, key) in ["ignore_exes", "ignore_classes"].iter().enumerate() {
                    self.exc[i] = gp_str("general", key, if i == 1 { "OperationStatusWindow" } else { "" }, &ini).split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                    self.exc_in[i].clear();
                }
            }
            _ => {}
        }
    }
    unsafe fn build_page(&mut self, p: usize) {
        match p {
            0 => self.page_general(),
            1 => self.page_keys(),
            2 => self.page_look(),
            3 => self.page_rules(),
            4 => self.page_exc(),
            _ => self.page_about(),
        }
    }
    fn search_rect(&self) -> R {
        // pill in the middle of the window, its width follows the window
        let w = (self.cw_ * 54 / 100).clamp(self.s(200), self.s(640)).min(self.cw_ - self.s(292)).max(self.s(80));
        ((self.cw_ - w) / 2, self.s(8), w, self.s(32))
    }
    unsafe fn place_search(&mut self) {
        if self.q_edit.is_null() {
            self.q_edit = CreateWindowExW(0, w("EDIT").as_ptr(), null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                                          0, 0, 10, 10, self.hw, null_mut(), g().hinst, null());
            SendMessageW(self.q_edit, 0x1501, 1, w(t("Find a setting", "Найти параметр")).as_ptr() as LPARAM); // EM_SETCUEBANNER
        }
        SendMessageW(self.q_edit, WM_SETFONT, self.f_body as WPARAM, 1);
        let r = self.search_rect();
        let th = self.s(19);
        SetWindowPos(self.q_edit, null_mut(), r.0 + self.s(40), r.1 + (r.3 - th) / 2, (r.2 - self.s(56)).max(0), th, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    // every page is built, then only the cards whose title (or section) matches stay, stacked anew
    unsafe fn build_search(&mut self) {
        let open = self.open;
        self.open = u32::MAX; // look inside collapsed cards too
        let q = self.query.clone();
        let top = self.y;
        let mut found: Vec<It> = Vec::new();
        let mut y = top;
        for p in 0..PAGES {
            self.items.clear();
            self.y = top;
            self.build_page(p);
            let (mut head, mut keep, mut dy, mut titled) = (String::new(), false, 0, false);
            let (mut card_end, mut rule) = (i32::MIN, 0);
            for mut it in std::mem::take(&mut self.items) {
                let inside_card = it.r.1 < card_end;
                if let K::Card(..) = it.k { card_end = it.r.1 + it.r.3; }
                let title = match &it.k {
                    _ if inside_card => None,
                    K::Card(s, _, _) if s.is_empty() => {
                        rule += 1;
                        self.rules.get(rule - 1).map(|r| r.exe.to_lowercase())
                    }
                    K::Head(s) | K::Title(s) => { head = s.to_lowercase(); keep = false; continue; }
                    K::Card(s, _, _) | K::Lbl(s) => Some(s.to_lowercase()),
                    _ => None,
                };
                if let Some(title) = title {
                    keep = title.contains(&q) || head.contains(&q);
                    if keep {
                        if !titled {
                            titled = true;
                            found.push(It { k: K::Head(page_name(p).to_string()), r: (self.cx, y, self.cwid, self.s(28)) });
                            y += self.s(34);
                        }
                        dy = y - it.r.1;
                        y += it.r.3 + self.s(4);
                    }
                }
                if keep && !matches!(it.k, K::Expand(_)) {
                    it.r.1 += dy;
                    found.push(it);
                } else if let K::Edit(_, h, _) = it.k {
                    DestroyWindow(h);
                }
            }
        }
        if found.is_empty() {
            found.push(It { k: K::Lbl(t("Nothing found", "Ничего не найдено").to_string()), r: (self.cx, y, self.cwid, self.s(24)) });
            y += self.s(24);
        }
        self.items = found;
        self.y = y;
        self.open = open;
    }
    unsafe fn set_page(&mut self, p: usize) {
        self.end_capture(false);
        self.page = p;
        self.scroll = 0;
        if self.query.is_empty() {
            self.load_page(p);
        } else {
            for i in 0..PAGES { self.load_page(i); }
        }
        self.rebuild();
    }

    fn head(&mut self, s: &str) {
        if self.y > self.hdr() + self.s(8) { self.y += self.s(14); }
        let r = (self.cx, self.y, self.cwid, self.s(28));
        self.items.push(It { k: K::Head(s.to_string()), r });
        self.y += self.s(34);
    }
    fn card(&mut self, title: &str, desc: &str, h: i32) -> R {
        let r = (self.cx, self.y, self.cwid, h);
        self.card_ix = self.items.len();
        self.items.push(It { k: K::Card(title.to_string(), desc.to_string(), 0), r });
        self.y += h + self.s(4);
        r
    }
    fn row(&mut self, title: &str, desc: &str) -> R {
        let h = if desc.is_empty() { self.s(52) } else { self.s(64) };
        self.card(title, desc, h)
    }
    fn reserve(&mut self, r: R, left: i32) {
        let need = r.0 + r.2 - left + self.s(12);
        if let K::Card(_, _, res) = &mut self.items[self.card_ix].k {
            *res = (*res).max(need);
        }
    }
    fn add_toggle(&mut self, r: R, tag: Tag, on: bool) {
        let b = (r.0 + r.2 - self.s(16 + 40), r.1 + (r.3 - self.s(20)) / 2, self.s(40), self.s(20));
        self.reserve(r, b.0 - self.s(70));
        self.items.push(It { k: K::Toggle(tag, on), r: b });
    }
    fn add_combo(&mut self, r: R, tag: Tag, opts: Vec<(&str, &str)>, sel: usize) {
        let wd = self.s(190);
        let b = (r.0 + r.2 - self.s(16) - wd, r.1 + (r.3 - self.s(32)) / 2, wd, self.s(32));
        self.reserve(r, b.0);
        self.items.push(It { k: K::Combo(tag, opts.into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), sel), r: b });
    }
    fn add_color(&mut self, r: R, tag: Tag, c: u32) {
        let b = (r.0 + r.2 - self.s(16 + 48), r.1 + (r.3 - self.s(32)) / 2, self.s(48), self.s(32));
        self.reserve(r, b.0);
        self.items.push(It { k: K::Color(tag, c), r: b });
    }
    // per-color reset button, to the left of the swatch
    fn add_color_reset(&mut self, r: R, tag: Tag) {
        let b = (r.0 + r.2 - self.s(16 + 48) - self.s(8) - self.s(36), r.1 + (r.3 - self.s(32)) / 2, self.s(36), self.s(32));
        self.reserve(r, b.0);
        self.items.push(It { k: K::ResetC(tag), r: b });
    }
    // true when the pill background / text color of both themes equals the built-in default
    unsafe fn pill_color_default(&self, bg: bool) -> bool {
        let (d, l) = (self.pill_cols(false), self.pill_cols(true));
        if bg { d.0 == 0x202020 && l.0 == 0xFFFFFF } else { d.1 == 0xFFFFFF && l.1 == 0x000000 }
    }
    unsafe fn pill_color_reset(&mut self, bg: bool) {
        let (d, l) = (self.pill_cols(false), self.pill_cols(true));
        if bg {
            self.write_pill(false, 0x202020, d.1);
            self.write_pill(true, 0xFFFFFF, l.1);
        } else {
            self.write_pill(false, d.0, 0xFFFFFF);
            self.write_pill(true, l.0, 0x000000);
        }
        PREVIEW = true;
    }
    fn add_btn(&mut self, r: R, tag: Tag, text: &str, icon: char, accent: bool, wd: i32) {
        self.add_btn_off(r, tag, text, icon, accent, wd, 0);
    }
    // `off`: extra distance from the right edge, to line several buttons up in one row
    fn add_btn_off(&mut self, r: R, tag: Tag, text: &str, icon: char, accent: bool, wd: i32, off: i32) {
        let b = (r.0 + r.2 - self.s(16) - wd - off, r.1 + (r.3 - self.s(32)) / 2, wd, self.s(32));
        self.reserve(r, b.0);
        self.items.push(It { k: K::Btn(tag, text.to_string(), icon, accent), r: b });
    }
    unsafe fn add_edit(&mut self, b: R, text: &str, tag: Tag) {
        let h = CreateWindowExW(0, w("EDIT").as_ptr(), w(text).as_ptr(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                                0, 0, 10, 10, self.hw, null_mut(), g().hinst, null());
        SendMessageW(h, WM_SETFONT, self.f_body as WPARAM, 1);
        self.items.push(It { k: K::Edit(tag, h, false), r: b });
    }
    unsafe fn row_edit(&mut self, r: R, text: &str, tag: Tag, wd: i32) {
        let b = (r.0 + r.2 - self.s(16) - wd, r.1 + (r.3 - self.s(32)) / 2, wd, self.s(32));
        self.reserve(r, b.0);
        self.add_edit(b, text, tag);
    }
    // numeric/text setting row from ini
    unsafe fn ini_edit(&mut self, title: &str, key: &str, def: &str, v: V, wd: i32) {
        let ini = tmp_ini();
        let val = gp_str("general", key, def, &ini);
        let r = self.row(title, "");
        let wd = self.s(wd);
        self.row_edit(r, val.trim(), Tag::Ini("general", key.to_string(), v), wd);
    }
    unsafe fn ini_toggle(&mut self, title: &str, key: &str, def: i32) {
        let ini = tmp_ini();
        let on = gp_int("general", key, def, &ini) != 0;
        let r = self.row(title, "");
        self.add_toggle(r, Tag::Ini("general", key.to_string(), V::Text), on);
    }

    unsafe fn page_general(&mut self) {
        let r = self.row(t("Language", "Язык"), "");
        let ini = tmp_ini();
        let lg = gp_str("general", "language", "", &ini).trim().to_ascii_lowercase();
        let lsel = LANGS.iter().position(|l| l.0 == lg).map_or(0, |i| i + 1);
        let mut items = vec![("", t("Use system setting", "Как в системе"))];
        items.extend(LANGS.iter().map(|l| (l.0, l.2)));
        self.add_combo(r, Tag::Lang, items, lsel);
        let r = self.row(t("Run at startup", "Запускать при входе в Windows"), "");
        let au = self.auto.unwrap_or(autostart_on());
        self.add_toggle(r, Tag::Autostart, au);
        self.head(t("Window sizes", "Размеры окон"));
        self.ini_edit(t("Width of a new window", "Ширина нового окна"), "default_width", "0.5", V::Flt(0.1, 1.0), 120);
        self.ini_edit(t("Window width presets", "Пресеты ширины окна"), "preset_widths", "0.5, 0.67, 1", V::List, 240);
        self.ini_edit(t("Window height presets", "Пресеты высоты окна"), "preset_heights", "0.33, 0.5, 0.67", V::List, 240);
        self.head(t("Window behavior", "Поведение окон"));
        let ini = tmp_ini();
        let r = self.row(t("Remember window layout after restart", "Запоминать расположение окон после перезапуска"), "");
        let on = gp_int("general", "remember_layout", 0, &ini) != 0;
        self.add_toggle(r, Tag::Ini("general", "remember_layout".into(), V::Text), on);
        self.ini_toggle(t("Restore a minimized window to its previous position", "Возвращать свёрнутое окно на прежнее место"), "remember_minimized_position", 0);
        self.ini_toggle(t("Restore a minimized window to its previous width", "Возвращать свёрнутому окну прежнюю ширину"), "remember_minimized_width", 1);
        self.ini_toggle(t("Always center the active column", "Всегда центрировать активную колонку"), "center_always", 0);
        self.ini_toggle(t("Open new windows next to the active window", "Открывать новые окна рядом с активным"), "new_window_next_to_active", 0);
        self.ini_toggle(t("Focus follows the mouse", "Фокус следует за курсором"), "focus_follows_mouse", 0);
        self.head(t("Scrolling", "Прокрутка"));
        self.ini_edit(t("Auto-scroll speed", "Скорость автопрокрутки"), "edge_scroll_speed", "160", V::Int(1, 200), 120);
        self.ini_edit(t("Mouse wheel scroll speed", "Скорость прокрутки колесом мыши"), "wheel_scroll", "160", V::Int(10, 2000), 120);
        self.head(t("Workspace names", "Имена рабочих областей"));
        let wd = self.s(240);
        for m in 0..g().mons.len().clamp(1, MAX_MON) {
            let title = mon_title(m);
            let r = self.row(&title, "");
            self.items.push(It { k: K::Expand(m + 1), r }); // bit 0 is the animations card
            if self.open & (1 << (m + 1)) == 0 { continue; }
            for k in 1..=NWS {
                let key = format!("{}.{}", g().mons.get(m).map(|x| x.id.as_str()).unwrap_or(""), k);
                let cur = gp_str("workspace_names", &key, "", &tmp_ini());
                let title = format!("{} {}", t("Workspace", "Рабочая область"), k);
                let r = self.row(&title, "");
                self.row_edit(r, cur.trim(), Tag::Ini("workspace_names", key, V::Text), wd);
            }
        }
    }

    unsafe fn tw(&self, st: &str) -> i32 {
        let dc = GetDC(self.hw);
        let old = SelectObject(dc, self.f_body);
        let v: Vec<u16> = st.encode_utf16().collect();
        let mut sz = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, v.as_ptr(), v.len() as i32, &mut sz);
        SelectObject(dc, old);
        ReleaseDC(self.hw, dc);
        sz.cx
    }
    unsafe fn page_keys(&mut self) {
        let mut fw = self.tw("Alt + Shift + Ctrl + PageDown") + self.s(32);
        for i in 0..self.binds.len() {
            for sl in 0..2 {
                fw = fw.max(self.tw(&combo_disp(&self.binds[i][sl])) + self.s(32));
            }
        }
        for (en, ru, list) in groups() {
            self.head(t(en, ru));
            for a in list {
                let (e, rr) = act_text(a);
                let r = self.row(&loc(&e, &rr), "");
                let fy = r.1 + (r.3 - self.s(32)) / 2;
                let f1 = (r.0 + r.2 - self.s(16) - fw, fy, fw, self.s(32));
                let f0 = (f1.0 - self.s(8) - fw, fy, fw, self.s(32));
                let rs = (f0.0 - self.s(8) - self.s(36), fy, self.s(36), self.s(32));
                self.reserve(r, rs.0);
                self.items.push(It { k: K::Hot(a, 0), r: f0 });
                self.items.push(It { k: K::Hot(a, 1), r: f1 });
                self.items.push(It { k: K::Reset(a), r: rs });
            }
        }
    }

    unsafe fn anim_sub(&self, key: &str) -> bool {
        let ini = tmp_ini();
        gp_int("general", "animations", 1, &ini) != 0 && gp_int("general", key, 1, &ini) != 0
    }
    // 0 all off, 1 partly, 2 all on
    unsafe fn anim_state(&self) -> u8 {
        match ANIM_KEYS.iter().filter(|k| self.anim_sub(k)).count() { 0 => 0, 3 => 2, _ => 1 }
    }
    unsafe fn set_anim(&mut self, key: &str, on: bool) {
        let mut v = ANIM_KEYS.map(|k| self.anim_sub(k));
        for (i, k) in ANIM_KEYS.iter().enumerate() {
            if *k == key { v[i] = on; }
            ini_write("general", k, if v[i] { "1" } else { "0" });
        }
        ini_write("general", "animations", if v.contains(&true) { "1" } else { "0" });
    }

    unsafe fn eff_light(&self) -> bool {
        match gp_str("general", "theme", "system", &tmp_ini()).trim().to_ascii_lowercase().as_str() {
            "light" => true,
            "dark" => false,
            _ => os_light(),
        }
    }
    unsafe fn pill_custom(&self) -> bool {
        self.pill_cols(false) == self.pill_cols(true)
    }
    unsafe fn pill_cols(&self, light: bool) -> (u32, u32) {
        let ini = tmp_ini();
        let (sec, bg, fg) = if light { ("pill_light", "FFFFFF", "000000") } else { ("pill", "202020", "FFFFFF") };
        let f = |k: &str, d: &str| {
            let c = gp_col(sec, k, d, &ini);
            ((c.r as u32) << 16) | ((c.g as u32) << 8) | c.b as u32
        };
        (f("background", bg), f("text", fg))
    }
    unsafe fn page_look(&mut self) {
        let th = match gp_str("general", "theme", "system", &tmp_ini()).trim().to_ascii_lowercase().as_str() { "light" => 1, "dark" => 2, _ => 0 };
        let r = self.row(t("Theme", "Тема"), "");
        self.add_combo(r, Tag::Theme, vec![("system", t("Use system setting", "Как в системе")), ("light", t("Light", "Светлая")), ("dark", t("Dark", "Тёмная"))], th);
        let r = self.row(t("Animations", "Анимации"), "");
        self.items.push(It { k: K::Expand(0), r });
        let on = self.anim_state() != 0;
        self.add_toggle((r.0, r.1, r.2 - self.s(40), r.3), Tag::AnimAll, on);
        let ini = tmp_ini();
        if self.open & 1 != 0 {
            for (i, (en, ru)) in [("Animate windows", "Анимация окон"),
                                  ("Animate workspace switching", "Анимация переключения рабочих областей"),
                                  ("Animate the overview", "Анимация обзора")].iter().enumerate() {
                let on = self.anim_sub(ANIM_KEYS[i]);
                let r = self.row(t(en, ru), "");
                self.add_toggle(r, Tag::Ini("general", ANIM_KEYS[i].into(), V::Text), on);
            }
            let cv = if gp_str("general", "animation_curve", "smooth", &ini).trim().eq_ignore_ascii_case("spring") { 1 } else { 0 };
            let r = self.row(t("Animation curve", "Кривая анимации"), "");
            self.add_combo(r, Tag::Curve, vec![("smooth", t("Smooth", "Плавная")), ("spring", t("Spring", "Пружина"))], cv);
            self.ini_edit(t("Animation speed", "Скорость анимации"), "animation_speed", "20", V::Flt(1.0, 1000.0), 120);
        }
        self.head(t("Spacing", "Отступы"));
        self.ini_edit(t("Gap between windows", "Расстояние между окнами"), "gap", "5", V::Int(0, 200), 120);
        let gap = gp_int("general", "gap", 5, &ini).max(0);
        self.ini_edit(t("Gap from screen edges", "Отступ от краёв экрана"), "outer_gap", &gap.to_string(), V::Int(0, 200), 120);
        self.head(t("Pill indicator", "Таблетка-индикатор"));
        let (bg, fg) = self.pill_cols(self.eff_light());
        let r = self.row(t("Pill background", "Фон таблетки"), "");
        self.add_color(r, Tag::PillBg, bg);
        self.add_color_reset(r, Tag::PillBgReset);
        let r = self.row(t("Pill outline and symbols", "Контур и символы таблетки"), "");
        self.add_color(r, Tag::PillFg, fg);
        self.add_color_reset(r, Tag::PillFgReset);
        let op = gp_str("pill", "opacity", "100", &ini);
        let r = self.row(t("Pill opacity", "Прозрачность таблетки"), "");
        let wd = self.s(120);
        self.row_edit(r, op.trim(), Tag::Ini("pill", "opacity".into(), V::Int(0, 100)), wd);
        let du = gp_str("pill", "duration", "1500", &ini);
        let r = self.row(t("How long the pill stays on screen", "Как долго таблетка остаётся на экране"), "");
        self.row_edit(r, du.trim(), Tag::Ini("pill", "duration".into(), V::Int(200, 100000)), wd);
        self.head(t("Active window outline", "Контур активного окна"));
        let bc = gp_col("border", "color", "00FFB7", &ini);
        let r = self.row(t("Outline color around the active window", "Цвет контура вокруг активного окна"), "");
        self.add_color(r, Tag::BorderCol, ((bc.r as u32) << 16) | ((bc.g as u32) << 8) | bc.b as u32);
        let bw = gp_str("border", "width", "2", &ini);
        let r = self.row(t("Outline width", "Толщина контура"), "");
        self.row_edit(r, bw.trim(), Tag::Ini("border", "width".into(), V::Int(0, 8)), wd);
        self.head(t("Window transparency", "Прозрачность окон"));
        for (key, en, ru) in [("opacity_active", "Active window opacity", "Прозрачность активного окна"),
                              ("opacity_inactive", "Inactive windows opacity", "Прозрачность неактивных окон")] {
            let v = gp_str("windows", key, "100", &ini);
            let r = self.row(t(en, ru), "");
            self.row_edit(r, v.trim(), Tag::Ini("windows", key.into(), V::Int(0, 100)), wd);
        }
    }

    unsafe fn page_rules(&mut self) {
        let r = self.row(t("Per-program rules", "Правила для программ"), "");
        let bw = self.s(190);
        self.add_btn(r, Tag::RuleAdd, t("Add rule", "Добавить правило"), '\u{E710}', true, bw);
        let aw = self.s(210);
        self.add_btn_off(r, Tag::RuleApply, t("Apply now", "Применить сейчас"), '\u{E72C}', false, aw, bw + self.s(10));
        let labels = [t("Workspace", "Раб. область"), t("Monitor", "Монитор"), t("Width, %", "Ширина, %"), t("Height, %", "Высота, %"), t("No border", "Без контура")];
        let widths_all = [96, 96, 96, 96, 110];
        // the monitor field only exists when there is more than one monitor
        let hm = g().mons.len() <= 1;
        let cols: Vec<usize> = (0..5).filter(|j| !(hm && *j == 1)).collect();
        let widths: Vec<i32> = cols.iter().map(|&j| widths_all[j]).collect();
        let avail = self.cwid - self.s(32);
        let (mut x, mut lines) = (0, 1);
        for wdt in widths.iter().copied() {
            let bb = self.s(wdt + 14);
            if x + bb > avail && x > 0 { lines += 1; x = 0; }
            x += bb;
        }
        for i in 0..self.rules.len() {
            let ru = self.rules[i].clone();
            let h = self.s(44) + lines * self.s(58) + self.s(6);
            let r = self.card("", "", h);
            self.items.push(It { k: K::Title(ru.exe.clone()), r: (r.0 + self.s(16), r.1 + self.s(8), r.2 - self.s(80), self.s(26)) });
            self.items.push(It { k: K::Btn(Tag::RuleDel(i), String::new(), '\u{E74D}', false), r: (r.0 + r.2 - self.s(16 + 36), r.1 + self.s(6), self.s(36), self.s(32)) });
            let (mut x, mut line) = (0, 0);
            for (jj, wdt) in widths.iter().enumerate() {
                let j = cols[jj];
                let bw = self.s(*wdt);
                if x + bw + self.s(14) > avail && x > 0 { line += 1; x = 0; }
                let fx = r.0 + self.s(16) + x;
                let fy = r.1 + self.s(42) + line * self.s(58);
                self.items.push(It { k: K::Lbl(labels[j].to_string()), r: (fx, fy, bw, self.s(18)) });
                let cb = (fx, fy + self.s(20), bw, self.s(32));
                match j {
                    0 => self.add_edit(cb, &ru.ws, Tag::RuleWs(i)),
                    1 => self.add_edit(cb, &ru.mon, Tag::RuleMon(i)),
                    2 => self.add_edit(cb, &ru.w, Tag::RuleW(i)),
                    3 => self.add_edit(cb, &ru.h, Tag::RuleH(i)),
                    _ => self.items.push(It { k: K::Toggle(Tag::RuleNob(i), ru.nob), r: (fx + self.s(60), fy + self.s(26), self.s(40), self.s(20)) }),
                }
                x += bw + self.s(14);
            }
        }
    }

    unsafe fn page_exc(&mut self) {
        let titles = [t("Don't manage windows of these programs", "Не управлять окнами этих программ"),
                      t("Don't manage windows with these classes", "Не управлять окнами с этими классами")];
        let ph = [t("Add a program", "Добавьте программу"), t("Add a window class", "Добавьте класс окна")];
        for x in 0..2 {
            self.head(titles[x]);
            let r = self.row(ph[x], "");
            let bw = self.s(110);
            self.add_btn(r, Tag::ExcAdd(x), t("Add", "Добавить"), '\u{E710}', true, bw);
            let ew = self.s(220);
            let mut left = r.0 + r.2 - self.s(16) - bw - self.s(8); // right edge of what is left of "Add"
            if x == 0 {
                // programs can also be picked in Explorer
                let pb = (left - bw, r.1 + (r.3 - self.s(32)) / 2, bw, self.s(32));
                self.items.push(It { k: K::Btn(Tag::ExcBrowse, t("Browse", "Обзор").to_string(), '\u{E8B7}', false), r: pb });
                left = pb.0 - self.s(8);
            }
            let b = (left - ew, r.1 + (r.3 - self.s(32)) / 2, ew, self.s(32));
            self.reserve(r, b.0);
            let cur = self.exc_in[x].clone();
            self.add_edit(b, &cur, Tag::ExcIn(x));
            for i in 0..self.exc[x].len() {
                let name = self.exc[x][i].clone();
                let r = self.row(&name, "");
                let b = (r.0 + r.2 - self.s(16 + 36), r.1 + (r.3 - self.s(32)) / 2, self.s(36), self.s(32));
                self.reserve(r, b.0);
                self.items.push(It { k: K::Btn(Tag::ExcDel(x, i), String::new(), '\u{E711}', false), r: b });
            }
        }
    }

    unsafe fn page_about(&mut self) {
        let r = self.row(concat!("NiriWin ", env!("CARGO_PKG_VERSION_MAJOR"), ".", env!("CARGO_PKG_VERSION_MINOR")), "");
        let bw = self.s(150);
        self.add_btn(r, Tag::Update, t("Updates", "Обновления"), '\u{E895}', false, bw);
        self.ini_toggle(t("Automatic update check", "Автообновление"), "auto_update", 1);
        self.head(t("Settings", "Настройки"));
        let r = self.row(t("Export settings", "Экспорт настроек"), "");
        self.add_btn(r, Tag::Export, t("Export", "Экспорт"), '\u{EDE1}', false, bw);
        let r = self.row(t("Import settings", "Импорт настроек"), "");
        self.add_btn(r, Tag::Import, t("Import", "Импорт"), '\u{E8B5}', false, bw);
    }

    // ----- animation -----
    fn shift(&self, y: i32) -> i32 {
        match self.rev {
            Some(v) if y >= v.top => ((1.0 - v.p * v.p * (3.0 - 2.0 * v.p)) * v.h as f32).round() as i32,
            _ => 0,
        }
    }
    unsafe fn knob_target(&self, tag: &Tag, on: bool) -> f32 {
        if matches!(tag, Tag::AnimAll) && self.anim_state() == 1 { 0.5 } else if on { 1.0 } else { 0.0 }
    }
    // remember where the switches are now, so they slide from there
    unsafe fn hold_knobs(&mut self) {
        if !g().cfg.anim { return; }
        for i in 0..self.items.len() {
            if let K::Toggle(tag, on) = &self.items[i].k {
                let key = (self.items[i].r.0, self.items[i].r.1);
                if !self.knobs.iter().any(|k| k.0 == key) {
                    let v = self.knob_target(tag, *on);
                    self.knobs.push((key, v));
                }
            }
        }
    }
    unsafe fn animate(&mut self) {
        QueryPerformanceCounter(&mut self.tlast);
        frames_on(F_SET, self.hw, T_FRAME);
    }
    unsafe fn expand(&mut self, i: usize, bit: usize) {
        let open = self.open & (1 << bit) == 0;
        let (top, old_end) = (self.items[i].r.1 + self.items[i].r.3, self.end_y);
        self.open ^= 1 << bit;
        self.rebuild();
        if !g().cfg.anim { return; }
        let h = (self.end_y - old_end).abs();
        if !open {
            // keep the rows until they have slid away
            self.open ^= 1 << bit;
            self.rebuild();
        }
        self.rev = Some(Rev { top, h, p: if open { 0.0 } else { 1.0 }, open, bit });
        self.layout_edits();
        self.animate();
    }
    unsafe fn tick(&mut self) {
        frame_done(F_SET);
        let mut now = 0i64;
        QueryPerformanceCounter(&mut now);
        let dt = ((now - self.tlast) as f64 / g().qf as f64).clamp(0.0, 0.05) as f32;
        self.tlast = now;
        let a = 1.0 - (-dt * 18.0).exp();
        if self.scrolling {
            let d = self.scroll_to - self.scroll;
            let step = (d as f32 * a).round() as i32;
            self.scroll += if step == 0 { d.signum() } else { step };
            self.scrolling = self.scroll != self.scroll_to;
        }
        let mut knobs = std::mem::take(&mut self.knobs);
        knobs.retain_mut(|(key, v)| {
            let t = self.items.iter().find_map(|it| match &it.k {
                K::Toggle(tag, on) if (it.r.0, it.r.1) == *key => Some(self.knob_target(tag, *on)),
                _ => None,
            });
            match t {
                Some(t) => { *v += (t - *v) * a; (t - *v).abs() > 0.02 }
                None => false,
            }
        });
        self.knobs = knobs;
        if let Some(mut v) = self.rev {
            v.p = (v.p + if v.open { dt } else { -dt } / 0.25).clamp(0.0, 1.0);
            self.rev = Some(v);
            if v.open && v.p >= 1.0 {
                self.rev = None;
            } else if !v.open && v.p <= 0.0 {
                self.open &= !(1 << v.bit);
                self.rebuild();
            }
        }
        self.layout_edits();
        InvalidateRect(self.hw, null(), 0);
        if !self.scrolling && self.knobs.is_empty() && self.rev.is_none() {
            frames_off(F_SET);
        }
    }

    // ----- geometry / hit testing -----
    unsafe fn layout_edits(&mut self) {
        let hdr = self.hdr();
        let fr = self.fly.as_ref().map(|f| f.r);
        let th = self.s(19);
        for it in &self.items {
            if let K::Edit(_, h, _) = &it.k {
                let y = it.r.1 - self.scroll - self.shift(it.r.1);
                let mut vis = GetFocus() == *h && y >= hdr && y + it.r.3 <= self.ch_;
                if let Some(v) = self.rev {
                    if it.r.1 >= v.top && y < v.top - self.scroll { vis = false; }
                }
                if let Some(f) = fr {
                    if it.r.0 < f.0 + f.2 && it.r.0 + it.r.2 > f.0 && y < f.1 + f.3 && y + it.r.3 > f.1 {
                        vis = false;
                    }
                }
                if vis && self.dirty && GetFocus() != *h {
                    let b = self.bar_rect();
                    if it.r.0 < b.0 + b.2 && it.r.0 + it.r.2 > b.0 && y < b.1 + b.3 && y + it.r.3 > b.1 { vis = false; }
                }
                SetWindowPos(*h, null_mut(), it.r.0 + self.s(10), y + (it.r.3 - th) / 2, it.r.2 - self.s(20), th,
                             SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | if vis { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW });
                if vis { InvalidateRect(*h, null(), 1); }
            }
        }
    }
    fn hit(&self, x: i32, y: i32) -> isize {
        if y < self.hdr() || x < self.nav_w() {
            return -1;
        }
        for (i, it) in self.items.iter().enumerate().rev() {
            let mut r = (it.r.0, it.r.1 - self.scroll, it.r.2, it.r.3);
            match it.k {
                K::Toggle(..) => r = (r.0 - self.s(64), r.1 - self.s(8), r.2 + self.s(72), r.3 + self.s(16)),
                K::Expand(..) | K::Combo(..) | K::Color(..) | K::Hot(..) | K::Reset(..) | K::ResetC(..) | K::Btn(..) => {}
                K::Edit(..) => {}
                _ => continue,
            }
            if inside(r, x, y) {
                return i as isize;
            }
        }
        -1
    }
    fn sb_thumb(&self) -> Option<R> {
        let hdr = self.hdr();
        let view = self.ch_ - hdr;
        let ms = self.max_scroll();
        if ms <= 0 || view <= 0 {
            return None;
        }
        let total = view + ms;
        let th = (view * view / total).max(self.s(36));
        let ty = hdr + (view - th) * self.scroll / ms;
        Some((self.cw_ - self.s(10), ty, self.s(6), th))
    }
    unsafe fn mark_reload(&mut self) {}
    unsafe fn mark_dirty(&mut self) {
        let was = self.dirty;
        self.dirty = true;
        if !was && self.ready {
            self.layout_edits();
        }
        InvalidateRect(self.hw, null(), 0);
    }
    fn bar_rect(&self) -> R {
        let nw = self.nav_w();
        let wd = self.s(580).min(self.cw_ - nw - self.s(40));
        (nw + (self.cw_ - nw - wd) / 2, self.ch_ - self.s(24 + 56), wd, self.s(56))
    }
    fn bar_btns(&self) -> (R, R) {
        let b = self.bar_rect();
        let sv = (b.0 + b.2 - self.s(12 + 170), b.1 + self.s(12), self.s(170), self.s(32));
        (sv, (sv.0 - self.s(8 + 100), sv.1, self.s(100), self.s(32)))
    }
    unsafe fn save(&mut self) {
        self.end_capture(false);
        if let Err(e) = std::fs::copy(from_w(&TMP), from_w(&g().ini)) {
            log_line(&format!("settings not saved: {e}"));
            balloon("NiriWin", t("Could not save the file", "Не удалось сохранить файл"));
            return;
        }
        if let Some(a) = self.auto.take() { set_autostart(a); }
        self.dirty = false;
        reload_config(false);
        SetWindowTextW(self.hw, w(win_title()).as_ptr());
        self.refresh_theme(false);
        if PREVIEW { PREVIEW = false; show_pill(); }
        self.rebuild();
    }
    unsafe fn cancel(&mut self) {
        self.end_capture(false);
        let _ = std::fs::copy(from_w(&g().ini), from_w(&TMP));
        self.auto = None;
        self.dirty = false;
        PREVIEW = false;
        let sc = self.scroll;
        let p = self.page;
        self.set_page(p);
        self.scroll = sc;
        self.clamp_scroll();
        self.layout_edits();
        InvalidateRect(self.hw, null(), 0);
    }

    // resets the open page only; staged: applied by "Save changes", undone by "Cancel"
    unsafe fn reset_page(&mut self) {
        self.end_capture(false);
        self.close_fly();
        let (keys, sections): (&[&str], &[&str]) = match self.page {
            0 => (&["language", "default_width", "preset_widths", "preset_heights", "remember_minimized_position",
                    "remember_minimized_width", "center_always", "new_window_next_to_active", "focus_follows_mouse",
                    "edge_scroll_speed", "wheel_scroll", "remember_layout"], &["workspace_names"]),
            1 => (&[], &["binds", "overview_binds"]),
            2 => (&["theme", "animations", "animate_windows", "animate_workspaces", "animate_overview", "animation_curve",
                    "animation_speed", "gap", "outer_gap"], &["pill", "pill_light", "border", "windows"]),
            3 => (&[], &["rules"]),
            _ => (&["ignore_exes", "ignore_classes"], &[]),
        };
        for key in keys {
            ini_del("general", key);
        }
        for sec in sections {
            WritePrivateProfileStringW(w(sec).as_ptr(), null(), null(), TMP.as_ptr());
        }
        PREVIEW = true;
        self.mark_dirty();
        let p = self.page;
        self.set_page(p);
    }

    // ----- editing -----
    unsafe fn edit_changed(&mut self, h: HWND) {
        if self.building {
            return;
        }
        let mut b = [0u16; 512];
        GetWindowTextW(h, b.as_mut_ptr(), 512);
        let text = from_w(&b);
        if h == self.q_edit {
            let q = text.trim().to_lowercase();
            if q != self.query {
                if self.query.is_empty() {
                    for i in 0..PAGES { self.load_page(i); }
                }
                self.query = q;
                self.scroll = 0;
                self.rebuild();
            }
            return;
        }
        if let Some(f) = &self.fly {
            if f.hex == h {
                let tt = text.trim().trim_start_matches('#');
                if tt.len() == 6 {
                    if let Ok(v) = u32::from_str_radix(tt, 16) {
                        let i = f.it;
                        if let Some(f) = &mut self.fly {
                            f.hsv = rgb2hsv(v);
                        }
                        self.fly_apply(i, false);
                        self.fly_commit(i);
                    }
                }
                return;
            }
        }
        if let Some(f) = &self.fly { if f.ed.contains(&h) { return; } }
        let idx = self.items.iter().position(|it| matches!(&it.k, K::Edit(_, hh, _) if *hh == h));
        let i = match idx { Some(i) => i, None => return };
        let tag = match &self.items[i].k { K::Edit(t, _, _) => t.clone(), _ => return };
        let tt = text.trim().to_string();
        let ok = match &tag {
            Tag::Ini(sec, key, v) => {
                let ok = validate(*v, &tt);
                if ok {
                    ini_write(sec, key, &tt);
                    if *sec == "pill" { PREVIEW = true; }
                    self.mark_reload();
                }
                ok
            }
            
            Tag::RuleWs(n) => { let ok = validate(V::OptInt(1, 9), &tt); if ok { self.rules[*n].ws = tt; self.save_rule(*n); } ok }
            Tag::RuleMon(n) => { let ok = validate(V::OptInt(1, g().mons.len().max(1) as i32), &tt); if ok { self.rules[*n].mon = tt; self.save_rule(*n); } ok }
            Tag::RuleW(n) => { let ok = validate(V::OptInt(10, 100), &tt); if ok { self.rules[*n].w = tt; self.save_rule(*n); } ok }
            Tag::RuleH(n) => { let ok = validate(V::OptInt(10, 100), &tt); if ok { self.rules[*n].h = tt; self.save_rule(*n); } ok }
            Tag::ExcIn(x) => { self.exc_in[*x] = tt; true }
            _ => true,
        };
        if let K::Edit(_, _, bad) = &mut self.items[i].k {
            *bad = !ok;
        }
        InvalidateRect(self.hw, null(), 0);
    }
    unsafe fn save_rule(&mut self, i: usize) {
        let (exe, val) = match self.rules.get(i) { Some(r) => (r.exe.trim().to_string(), rule_value(r)), None => return };
        if exe.is_empty() {
            return;
        }
        ini_write("rules", &exe, &val);
        self.rules[i].orig = exe;
    }
    unsafe fn save_exc(&mut self, x: usize) {
        ini_write("general", if x == 0 { "ignore_exes" } else { "ignore_classes" }, &self.exc[x].join(", "));
        self.mark_reload();
    }
    unsafe fn save_binds(&mut self, a: usize) {
        let v: Vec<String> = self.binds[a].iter().filter(|s| !s.is_empty()).map(|s| s.replace("+,", "+Comma")).collect();
        ini_write(act_sec(a), &act_name(a), &v.join(", "));
        self.mark_reload();
    }
    unsafe fn write_pill(&mut self, light: bool, bg: u32, fg: u32) {
        let sec = if light { "pill_light" } else { "pill" };
        let dim = hex_of(mix(bg, fg, 0.5));
        ini_write(sec, "background", &hex_of(bg));
        ini_write(sec, "border", &hex_of(fg));
        ini_write(sec, "text", &hex_of(fg));
        ini_write(sec, "accent", &hex_of(fg));
        ini_write(sec, "dots", &dim);
        ini_write(sec, "divider", &dim);
        ini_write(sec, "badge_text", &hex_of(bg));
    }
    unsafe fn pill_defaults(&mut self) {
        let d = [("pill", ["202020", "484848", "FFFFFF", "FFFFFF", "808080", "808080", "202020"]),
                 ("pill_light", ["FFFFFF", "000000", "000000", "000000", "000000", "000000", "FFFFFF"])];
        for (sec, v) in d {
            for (k, val) in ["background", "border", "text", "accent", "dots", "divider", "badge_text"].iter().zip(v.iter()) {
                ini_write(sec, k, val);
            }
        }
        PREVIEW = true;
    }
    unsafe fn apply_color(&mut self, tag: &Tag, c: u32) {
        match tag {
            Tag::PillBg => { let (_, fg) = self.pill_cols(self.eff_light()); self.write_pill(false, c, fg); self.write_pill(true, c, fg); PREVIEW = true; }
            Tag::PillFg => { let (bg, _) = self.pill_cols(self.eff_light()); self.write_pill(false, bg, c); self.write_pill(true, bg, c); PREVIEW = true; }
            Tag::BorderCol => ini_write("border", "color", &hex_of(c)),
            _ => {}
        }
        self.mark_reload();
    }

    // ----- hotkey capture -----
    unsafe fn begin_capture(&mut self, a: usize, s: usize) {
        if self.cap.is_none() {
            CAPTURING = true;
            unreg_hotkeys();
        }
        self.cap = Some((a, s));
        self.cap_err.clear();
        SetFocus(self.hw);
        InvalidateRect(self.hw, null(), 0);
    }
    unsafe fn end_capture(&mut self, _c: bool) {
        if self.cap.take().is_some() {
            CAPTURING = false;
            self.cap_err.clear();
            reload_config(false);
            InvalidateRect(self.hw, null(), 0);
        }
    }
    unsafe fn cap_fail(&mut self, msg: String) {
        self.cap_err = msg;
        SetTimer(self.hw, T_ERR, 2500, None);
        InvalidateRect(self.hw, null(), 0);
    }
    unsafe fn cap_store(&mut self, a: usize, s: usize, combo: String) {
        let c = ctx(a);
        for o in 0..self.binds.len() {
            if ctx(o) != c { continue; }
            for sl in 0..2 {
                if (o, sl) != (a, s) && !self.binds[o][sl].is_empty() && canon_eq(&self.binds[o][sl], &combo, c) {
                    let (e, r) = act_text(o);
                    self.cap_fail(format!("{}: {}", t("Already used", "Уже используется"), loc(&e, &r)));
                    return;
                }
            }
        }
        self.binds[a][s] = combo;
        self.save_binds(a);
        self.end_capture(true);
        self.rebuild();
    }
    unsafe fn on_cap_key(&mut self, vk: u32) {
        if matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
            return;
        }
        let dn = |k: u16| GetKeyState(k as i32) < 0;
        let (alt, ctl, sh) = (dn(VK_MENU), dn(VK_CONTROL), dn(VK_SHIFT));
        let win = dn(VK_LWIN) || dn(VK_RWIN);
        let none = !(alt || ctl || sh || win);
        let (a, s) = match self.cap { Some(c) => c, None => return };
        if vk == 0x1B && none {
            self.end_capture(false);
            return;
        }
        if vk == 0x08 && none {
            self.binds[a][s].clear();
            self.save_binds(a);
            self.end_capture(true);
            self.rebuild();
            return;
        }
        let name = match vk_name(vk) { Some(n) => n, None => return };
        if none && ctx(a) != 1 {
            self.cap_fail(t("Add Alt, Ctrl, Shift or Win", "Добавьте Alt, Ctrl, Shift или Win").to_string());
            return;
        }
        let mut combo = String::new();
        if alt { combo.push_str("Alt+"); }
        if sh { combo.push_str("Shift+"); }
        if ctl { combo.push_str("Ctrl+"); }
        if win { combo.push_str("Win+"); }
        combo.push_str(&name);
        self.cap_store(a, s, combo);
    }
    // ----- flyouts -----
    unsafe fn close_fly(&mut self) {
        if let Some(f) = self.fly.take() {
            if !f.hex.is_null() {
                DestroyWindow(f.hex);
            }
            for h in &f.ed { DestroyWindow(*h); }
            if self.ready {
                self.layout_edits();
                InvalidateRect(self.hw, null(), 0);
            }
        }
    }
    unsafe fn open_combo(&mut self, i: usize) {
        let (r, n, _) = match &self.items[i].k { K::Combo(_, o, s) => (self.items[i].r, o.len(), *s), _ => return };
        let h = n as i32 * self.s(36) + self.s(8);
        let y = r.1 - self.scroll;
        let mut fy = y + r.3 + self.s(2);
        if fy + h > self.ch_ { fy = y - h - self.s(2); }
        self.fly = Some(Fly { it: i, r: (r.0, fy, r.2, h), combo: true, hsv: [0.0; 3], hex: null_mut(), drag: 0, hot: -1, sv: Vec::new(), sv_hue: -1.0, bar: Vec::new(), rule: false, ed: Vec::new(), bad: [false; 5] });
        self.layout_edits();
        InvalidateRect(self.hw, null(), 0);
    }
    fn rule_geo(&self, f: &Fly) -> ([R; 5], R) {
        let (pad, rh) = (self.s(14), self.s(44));
        let rx = f.r.0 + f.r.2 - pad;
        let bx = |i: i32, wd: i32, x: i32| (x, f.r.1 + pad + i * rh + (rh - self.s(32)) / 2, wd, self.s(32));
        // with a single monitor the monitor field is hidden and the width/height row moves up
        let hm = g().mons.len() <= 1;
        let (row3, rows) = if hm { (2, 3) } else { (3, 4) };
        let mut b = [bx(0, self.s(110), rx - self.s(220)), bx(1, self.s(80), rx - self.s(80)), bx(2, self.s(80), rx - self.s(80)),
                 bx(row3, self.s(80), rx - self.s(170)), bx(row3, self.s(80), rx - self.s(80))];
        if hm { b[2] = (0, 0, 0, 0); }
        (b, (f.r.0 + pad, f.r.1 + pad + rows * rh + self.s(6), f.r.2 - 2 * pad, self.s(34)))
    }
    fn rule_browse(&self, f: &Fly) -> R {
        let (pad, rh) = (self.s(14), self.s(44));
        (f.r.0 + f.r.2 - pad - self.s(104), f.r.1 + pad + (rh - self.s(32)) / 2, self.s(104), self.s(32))
    }
    unsafe fn open_rule_fly(&mut self, i: usize) {
        let r = self.items[i].r;
        let rows = if g().mons.len() <= 1 { 3 } else { 4 };
        let (wd, h) = (self.s(340), self.s(14 + rows * 44 + 6 + 34 + 14));
        let y = r.1 - self.scroll;
        let mut fy = y + r.3 + self.s(4);
        if fy + h > self.ch_ { fy = (y - h - self.s(4)).max(self.hdr() - self.s(20)); }
        let fx = (r.0 + r.2 - wd).max(self.nav_w() + self.s(8));
        let mut f = Fly { it: i, r: (fx, fy, wd, h), combo: false, hsv: [0.0; 3], hex: null_mut(), drag: 0, hot: -1, sv: Vec::new(), sv_hue: -1.0, bar: Vec::new(), rule: true, ed: Vec::new(), bad: [false; 5] };
        crumb("rule_fly:create_edits");
        let (boxes, _) = self.rule_geo(&f);
        self.building = true;
        for (bi, b) in boxes.into_iter().enumerate() {
            let h = CreateWindowExW(0, w("EDIT").as_ptr(), w("").as_ptr(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                                    b.0 + self.s(10), b.1 + (b.3 - self.s(19)) / 2, b.2 - self.s(20), self.s(19), self.hw, null_mut(), g().hinst, null());
            SendMessageW(h, WM_SETFONT, self.f_body as WPARAM, 1);
            f.ed.push(h);
        }
        if g().mons.len() <= 1 && f.ed.len() == 5 && !f.ed[2].is_null() {
            ShowWindow(f.ed[2], SW_HIDE);
        }
        self.building = false;
        if f.ed.iter().any(|h| h.is_null()) {
            for h in &f.ed { if !h.is_null() { DestroyWindow(*h); } }
            return;
        }
        let first = f.ed[0];
        crumb("rule_fly:focus");
        self.fly = Some(f); // set before SetFocus: it sends messages that re-enter the window proc
        self.layout_edits();
        SetFocus(first);
        InvalidateRect(self.hw, null(), 0);
    }
    unsafe fn rule_fly_add(&mut self) {
        crumb("rule_add:read");
        let hs: Vec<HWND> = match &self.fly { Some(f) if f.rule && f.ed.len() == 5 => f.ed.clone(), _ => return };
        let rd = |h: HWND| { let mut b = [0u16; 128]; GetWindowTextW(h, b.as_mut_ptr(), 128); from_w(&b).trim().to_string() };
        let mut v: Vec<String> = hs.iter().map(|h| rd(*h)).collect();
        let bad = [v[0].is_empty() || v[0].contains('=') || v[0].starts_with([';', '#']), !validate(V::OptInt(1, 9), &v[1]), !validate(V::OptInt(1, g().mons.len().max(1) as i32), &v[2]),
                   !validate(V::OptInt(10, 100), &v[3]), !validate(V::OptInt(10, 100), &v[4])];
        if bad.iter().any(|b| *b) {
            if let Some(f) = &mut self.fly { f.bad = bad; }
            InvalidateRect(self.hw, null(), 0);
            return;
        }
        v[0] = rules::norm_exe(&v[0]);
        let key = v[0].clone();
        crumb("rule_add:close_fly");
        self.close_fly();
        crumb("rule_add:update_list");
        // one rule per program: drop the old one from the list and from the file
        let mut i = 0;
        while i < self.rules.len() {
            if rules::norm_exe(&self.rules[i].exe) == key {
                let old = self.rules.remove(i);
                if !old.orig.is_empty() { ini_del("rules", &old.orig); }
            } else {
                i += 1;
            }
        }
        self.rules.insert(0, RuleUi { orig: key.clone(), exe: key, ws: v[1].clone(), mon: v[2].clone(), w: v[3].clone(), h: v[4].clone(), nob: false });
        crumb("rule_add:save");
        self.save_rule(0);
        crumb("rule_add:rebuild");
        self.rebuild();
        crumb("");
    }
    fn fly_geo(&self, f: &Fly) -> (R, R, R, R) {
        let pad = self.s(14);
        let sv = (f.r.0 + pad, f.r.1 + pad, f.r.2 - 2 * pad, self.s(150));
        let hue = (sv.0, sv.1 + sv.3 + self.s(12), sv.2, self.s(16));
        let y = hue.1 + hue.3 + self.s(14);
        let sw = (sv.0, y, self.s(40), self.s(32));
        let hb = (sw.0 + sw.2 + self.s(10), y, self.s(140), self.s(32));
        (sv, hue, sw, hb)
    }
    unsafe fn open_color(&mut self, i: usize) {
        let c = match &self.items[i].k { K::Color(_, c) => *c, _ => return };
        let r = self.items[i].r;
        let (wd, h) = (self.s(280), self.s(14 + 150 + 12 + 16 + 14 + 32 + 14));
        let y = r.1 - self.scroll;
        let mut fy = y + r.3 + self.s(4);
        if fy + h > self.ch_ { fy = (y - h - self.s(4)).max(self.hdr() - self.s(20)); }
        let fx = (r.0 + r.2 - wd).max(self.nav_w() + self.s(8));
        let mut f = Fly { it: i, r: (fx, fy, wd, h), combo: false, hsv: rgb2hsv(c), hex: null_mut(), drag: 0, hot: -1, sv: Vec::new(), sv_hue: -1.0, bar: Vec::new(), rule: false, ed: Vec::new(), bad: [false; 5] };
        let (_, _, _, hb) = self.fly_geo(&f);
        self.building = true;
        f.hex = CreateWindowExW(0, w("EDIT").as_ptr(), w(&hex_of(c)).as_ptr(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                                hb.0 + self.s(24), hb.1 + (hb.3 - self.s(19)) / 2, hb.2 - self.s(32), self.s(19), self.hw, null_mut(), g().hinst, null());
        SendMessageW(f.hex, WM_SETFONT, self.f_body as WPARAM, 1);
        SendMessageW(f.hex, 0xC5, 6, 0);
        self.building = false;
        self.fly = Some(f);
        self.fly_cache();
        self.layout_edits();
        InvalidateRect(self.hw, null(), 0);
    }
    fn fly_cache(&mut self) {
        let (sv, hue) = match &self.fly { Some(f) if !f.combo && !f.rule => { let g = self.fly_geo(f); (g.0, g.1) } _ => return };
        if let Some(f) = &mut self.fly {
            if f.bar.len() != hue.2 as usize {
                f.bar = (0..hue.2).map(|x| hsv2rgb(x as f32 / (hue.2 - 1) as f32 * 359.0, 1.0, 1.0)).collect();
            }
            if f.sv.len() != (sv.2 * sv.3) as usize || f.sv_hue != f.hsv[0] {
                f.sv_hue = f.hsv[0];
                let base = hsv2rgb(f.hsv[0], 1.0, 1.0);
                let (br, bg, bb) = (((base >> 16) & 255) as f32, ((base >> 8) & 255) as f32, (base & 255) as f32);
                f.sv.clear();
                for y in 0..sv.3 {
                    let v = 1.0 - y as f32 / (sv.3 - 1) as f32;
                    for x in 0..sv.2 {
                        let s = x as f32 / (sv.2 - 1) as f32;
                        let k = |b: f32| ((255.0 * (1.0 - s) + b * s) * v) as u32;
                        f.sv.push((k(br) << 16) | (k(bg) << 8) | k(bb));
                    }
                }
            }
        }
    }
    // recompute color from hsv, update the item (and hex box)
    unsafe fn fly_apply(&mut self, it: usize, set_hex: bool) {
        self.fly_cache();
        let (hsv, hex) = match &self.fly { Some(f) => (f.hsv, f.hex), None => return };
        let c = hsv2rgb(hsv[0], hsv[1], hsv[2]);
        if let K::Color(_, col) = &mut self.items[it].k { *col = c; }
        if set_hex {
            self.building = true;
            SetWindowTextW(hex, w(&hex_of(c)).as_ptr());
            self.building = false;
        }
        if let Some(f) = &self.fly { self.inv(f.r); }
        if let Some(r) = self.item_rect(it as isize) { self.inv(r); }
    }
    unsafe fn fly_commit(&mut self, it: usize) {
        if let K::Color(tag, c) = self.items[it].k.clone() {
            self.apply_color(&tag, c);
        }
    }
    unsafe fn fly_down(&mut self, x: i32, y: i32) {
        let f = match &self.fly { Some(f) => f, None => return };
        if f.rule {
            let (_, add) = self.rule_geo(f);
            let br = self.rule_browse(f);
            if inside(br, x, y) {
                if let Some(p) = extra::pick_exe(self.hw) {
                    let name = p.rsplit('\\').next().unwrap_or("").to_string();
                    let h0 = f.ed[0];
                    SetWindowTextW(h0, w(&name).as_ptr());
                    if let Some(f) = &mut self.fly { f.bad[0] = false; }
                    InvalidateRect(self.hw, null(), 0);
                }
                return;
            }
            if inside(add, x, y) { self.rule_fly_add(); }
            return;
        }
        if f.combo {
            let j = (y - f.r.1 - self.s(4)) / self.s(36);
            let it = f.it;
            let n = match &self.items[it].k { K::Combo(_, o, _) => o.len(), _ => 0 };
            if j >= 0 && (j as usize) < n {
                self.apply_combo(it, j as usize);
            }
            return;
        }
        let (sv, hue, _, _) = self.fly_geo(f);
        let d = if inside(sv, x, y) { 1 } else if inside((hue.0, hue.1 - self.s(6), hue.2, hue.3 + self.s(12)), x, y) { 2 } else { 0 };
        if d != 0 {
            if let Some(f) = &mut self.fly { f.drag = d; }
            SetCapture(self.hw);
            self.fly_drag(x, y);
        }
    }
    unsafe fn fly_drag(&mut self, x: i32, y: i32) {
        let f = match &self.fly { Some(f) => f, None => return };
        let (sv, hue, _, _) = self.fly_geo(f);
        let (d, it) = (f.drag, f.it);
        let cl = |v: f32| v.clamp(0.0, 1.0);
        if let Some(f) = &mut self.fly {
            if d == 1 {
                f.hsv[1] = cl((x - sv.0) as f32 / (sv.2 - 1) as f32);
                f.hsv[2] = 1.0 - cl((y - sv.1) as f32 / (sv.3 - 1) as f32);
            } else if d == 2 {
                f.hsv[0] = cl((x - hue.0) as f32 / (hue.2 - 1) as f32) * 359.0;
            }
        }
        self.fly_apply(it, false);
    }
    unsafe fn apply_combo(&mut self, it: usize, opt: usize) {
        let (tag, val) = match &self.items[it].k { K::Combo(t, o, _) => (t.clone(), o[opt].0.clone()), _ => return };
        self.close_fly();
        match tag {
            Tag::Lang => ini_write("general", "language", &val),
            Tag::Theme => ini_write("general", "theme", &val),
            Tag::Curve => ini_write("general", "animation_curve", &val),
            _ => {}
        }
        self.rebuild();
    }

    // ----- clicks -----
    unsafe fn activate(&mut self, i: usize) {
        if matches!(self.items[i].k, K::Toggle(..)) {
            self.hold_knobs();
            self.animate();
        }
        match self.items[i].k.clone() {
            K::Expand(bit) => self.expand(i, bit),
            K::Toggle(Tag::AnimAll, _) => {
                let n = if self.anim_state() == 2 { "0" } else { "1" };
                for k in ANIM_KEYS { ini_write("general", k, n); }
                ini_write("general", "animations", n);
                self.rebuild();
            }
            K::Toggle(Tag::Ini(_, key, _), on) if ANIM_KEYS.contains(&key.as_str()) => {
                self.set_anim(&key, !on);
                self.rebuild();
            }
            K::Toggle(tag, on) => {
                let n = !on;
                match &tag {
                    Tag::Ini(sec, key, _) => { ini_write(sec, key, if n { "1" } else { "0" }); self.mark_reload(); }
                    Tag::Autostart => { self.auto = Some(n); self.mark_dirty(); }
                    Tag::RuleNob(r) => { self.rules[*r].nob = n; self.save_rule(*r); }
                    _ => {}
                }
                self.items[i].k = K::Toggle(tag, n);
            }
            K::Combo(..) => self.open_combo(i),
            K::Color(..) => self.open_color(i),
            K::Hot(a, s) => self.begin_capture(a, s),
            K::Reset(a) => {
                let mut v = split_combos(&act_def(a));
                while v.len() < 2 { v.push(String::new()); }
                self.binds[a] = v;
                ini_write(act_sec(a), &act_name(a), &act_def(a));
                self.rebuild();
            }
            K::ResetC(tag) => {
                match tag {
                    Tag::PillBgReset => self.pill_color_reset(true),
                    _ => self.pill_color_reset(false),
                }
                self.rebuild();
            }
            K::Btn(Tag::RuleAdd, ..) => self.open_rule_fly(i),
            K::Btn(tag, ..) => self.on_btn(tag),
            _ => {}
        }
        InvalidateRect(self.hw, null(), 0);
    }
    unsafe fn on_btn(&mut self, tag: Tag) {
        match tag {
            Tag::RuleAdd => {}
            Tag::Update => update::check(true),
            // rules work on the saved config, so save pending edits first
            Tag::RuleApply => {
                if self.dirty { self.save(); }
                let n = rules::apply_now();
                balloon("NiriWin", &format!("{}: {n}", t("Rules applied to windows", "Правила применены к окнам")));
            }
            // export works on the saved file, so save pending edits first
            Tag::Export => {
                if self.dirty { self.save(); }
                extra::export_config(self.hw);
                self.rebuild();
            }
            Tag::Import => {
                if extra::import_config(self.hw) {
                    self.cancel(); // re-read the loaded file
                    SetWindowTextW(self.hw, w(win_title()).as_ptr());
                    self.refresh_theme(true);
                }
            }
            Tag::RuleDel(i) => {
                if !self.rules[i].orig.is_empty() {
                    ini_del("rules", &self.rules[i].orig);
                }
                self.rules.remove(i);
                self.mark_reload();
                self.rebuild();
            }
            Tag::ExcAdd(x) => {
                let s = self.exc_in[x].trim().to_string();
                if !s.is_empty() && !self.exc[x].iter().any(|e| e.eq_ignore_ascii_case(&s)) {
                    self.exc[x].push(s);
                    self.save_exc(x);
                }
                self.exc_in[x].clear();
                self.rebuild();
            }
            Tag::ExcBrowse => {
                if let Some(path) = extra::pick_exe(self.hw) {
                    let name = path.rsplit('\\').next().unwrap_or("").to_string();
                    if !name.is_empty() && !self.exc[0].iter().any(|e| e.eq_ignore_ascii_case(&name)) {
                        self.exc[0].push(name);
                        self.save_exc(0);
                        self.rebuild();
                    }
                }
            }
            Tag::ExcDel(x, i) => {
                self.exc[x].remove(i);
                self.save_exc(x);
                self.rebuild();
            }
            Tag::PillRevert => {
                self.pill_defaults();
                self.rebuild();
            }
            _ => {}
        }
    }
    unsafe fn lbtn_down(&mut self, x: i32, y: i32) {
        CAP_DOWN = self.cap_hit(x, y);
        if CAP_DOWN >= 0 {
            SetCapture(self.hw);
            return;
        }
        let hit = if self.fly.is_none() && !(self.dirty && inside(self.bar_rect(), x, y)) { self.hit(x, y) } else { -1 };
        let edit = match self.items.get(hit as usize).map(|it| (&it.k, it.r.0)) {
            Some((K::Edit(_, h, _), left)) => Some((*h, left)),
            _ => None,
        };
        self.blur_edit(edit.map_or(null_mut(), |e| e.0));
        if let Some((h, left)) = edit {
            ShowWindow(h, SW_SHOW);
            SetFocus(h);
            self.layout_edits();
            // caret where the click was (EM_CHARFROMPOS, EM_SETSEL)
            let at = (x - left - self.s(10)).max(0) as u32 & 0xFFFF;
            let pos = SendMessageW(h, 0x00D7, 0, at as LPARAM) as usize & 0xFFFF;
            SendMessageW(h, 0x00B1, pos, pos as LPARAM);
            InvalidateRect(self.hw, null(), 0);
            return;
        }
        if let Some(f) = &self.fly {
            if inside(f.r, x, y) { self.fly_down(x, y); } else { self.close_fly(); }
            return;
        }
        if self.dirty && inside(self.bar_rect(), x, y) {
            let (sv, ca) = self.bar_btns();
            if inside(sv, x, y) { self.save(); } else if inside(ca, x, y) { self.cancel(); }
            return;
        }
        if self.cap.is_some() {
            self.end_capture(false);
        }
        if inside(self.search_rect(), x, y) {
            SetFocus(self.q_edit);
            return;
        }
        if GetFocus() == self.q_edit {
            SetFocus(self.hw);
        }
        if inside(self.reset_rect(), x, y) {
            self.reset_page();
            return;
        }
        if inside(self.ham_rect(), x, y) {
            self.nav_open = !self.nav_open;
            self.rebuild();
            return;
        }
        for i in 0..PAGES {
            if inside(self.nav_rect(i), x, y) {
                if self.page != i || !self.query.is_empty() {
                    self.query.clear();
                    SetWindowTextW(self.q_edit, w("").as_ptr());
                    self.set_page(i);
                }
                return;
            }
        }
        if x >= self.cw_ - self.s(16) && y >= self.hdr() {
            if let Some(th) = self.sb_thumb() {
                if y >= th.1 && y < th.1 + th.3 {
                    self.scrolling = false;
                    self.sb_drag = Some((y, self.scroll));
                } else {
                    self.scrolling = false;
                    self.scroll += if y < th.1 { -(self.ch_ - self.hdr()) } else { self.ch_ - self.hdr() };
                    self.clamp_scroll();
                    self.layout_edits();
                    InvalidateRect(self.hw, null(), 0);
                }
                SetCapture(self.hw);
                return;
            }
        }
        self.down = self.hit(x, y);
        if self.down >= 0 {
            SetCapture(self.hw);
        }
    }
    unsafe fn lbtn_up(&mut self, x: i32, y: i32) {
        ReleaseCapture();
        let cap = std::mem::replace(&mut CAP_DOWN, -1);
        if cap >= 0 {
            if self.cap_hit(x, y) == cap {
                match cap {
                    0 => { ShowWindow(self.hw, SW_MINIMIZE); }
                    1 => { ShowWindow(self.hw, if IsZoomed(self.hw) != 0 { SW_RESTORE } else { SW_MAXIMIZE }); }
                    _ => { PostMessageW(self.hw, WM_CLOSE, 0, 0); }
                }
            }
            return;
        }
        self.sb_drag = None;
        let mut commit = None;
        if let Some(f) = &mut self.fly {
            if f.drag != 0 {
                f.drag = 0;
                commit = Some(f.it);
            }
        }
        if let Some(i) = commit {
            self.fly_apply(i, true);
            self.fly_commit(i);
            return;
        }
        let d = self.down;
        self.down = -1;
        if d >= 0 && self.hit(x, y) == d {
            self.activate(d as usize);
        }
    }
    unsafe fn mouse_move(&mut self, x: i32, y: i32) {
        if !self.tracking {
            let mut te = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hw, dwHoverTime: 0 };
            TrackMouseEvent(&mut te);
            self.tracking = true;
        }
        if self.fly.as_ref().map(|f| f.drag != 0).unwrap_or(false) {
            self.fly_drag(x, y);
            return;
        }
        if let Some((sy, ss)) = self.sb_drag {
            if let Some(th) = self.sb_thumb() {
                let view = self.ch_ - self.hdr();
                let room = (view - th.3).max(1);
                self.scroll = ss + (y - sy) * self.max_scroll() / room;
                self.clamp_scroll();
                self.layout_edits();
                InvalidateRect(self.hw, null(), 0);
            }
            return;
        }
        let mut changed = false;
        let old_hot = self.hot;
        let old_nav = self.nav_hot;
        let (s4, s36) = (self.s(4), self.s(36));
        if let Some(f) = &mut self.fly {
            let nh = if f.combo && inside(f.r, x, y) { ((y - f.r.1 - s4) / s36) as isize } else { -1 };
            if nh != f.hot { f.hot = nh; changed = true; }
        } else {
            let nh = self.hit(x, y);
            if nh != self.hot { self.hot = nh; changed = true; }
        }
        let mut nn: isize = -1;
        if inside(self.ham_rect(), x, y) { nn = 100; }
        if inside(self.reset_rect(), x, y) { nn = 101; }
        if self.cap_hit(x, y) >= 0 { nn = 102 + self.cap_hit(x, y) as isize; }
        for i in 0..PAGES { if inside(self.nav_rect(i), x, y) { nn = i as isize; } }
        if nn != self.nav_hot { self.nav_hot = nn; changed = true; }
        if changed {
            if let Some(f) = &self.fly { self.inv(f.r); return; }
            if self.hot != old_hot {
                if let Some(r) = self.item_rect(old_hot) { self.inv(r); }
                if let Some(r) = self.item_rect(self.hot) { self.inv(r); }
            }
            if self.nav_hot != old_nav {
                self.inv((0, 0, self.nav_w(), self.ch_));
                self.inv(self.reset_rect());
                self.inv((self.cap_rect(0).0, 0, self.s(138), self.s(40)));
            }
        }
    }
    // leaves the value field being typed into, if any
    unsafe fn blur_edit(&mut self, keep: HWND) {
        let f = GetFocus();
        if f != keep && self.items.iter().any(|it| matches!(&it.k, K::Edit(_, h, _) if *h == f)) {
            SetFocus(self.hw);
        }
    }
    unsafe fn wheel(&mut self, delta: i32) {
        self.blur_edit(null_mut());
        self.close_fly();
        let base = if self.scrolling { self.scroll_to } else { self.scroll };
        let to = (base - delta * self.s(60) / 120).clamp(0, self.max_scroll());
        if g().cfg.anim {
            self.scroll_to = to;
            self.scrolling = to != self.scroll;
            if self.scrolling { self.animate(); }
        } else {
            self.scroll = to;
            self.layout_edits();
            InvalidateRect(self.hw, null(), 0);
        }
    }
}

fn win_title() -> &'static str {
    "NiriWin"
}
static mut PREVIEW: bool = false;

// ---------- painting ----------
impl Ui {
    unsafe fn icon(&self, dc: HDC, f: HFONT, c: u32, r: R, ch: char) {
        txt(dc, f, c, r, &ch.to_string(), DT_CENTER);
    }
    unsafe fn ensure_bb(&mut self, hdc: HDC) {
        if !self.bb_dc.is_null() && self.bb_w == self.cw_ && self.bb_h == self.ch_ {
            return;
        }
        self.free_bb();
        self.bb_dc = CreateCompatibleDC(hdc);
        SetLayout(self.bb_dc, 0);
        self.bb_bmp = CreateCompatibleBitmap(hdc, self.cw_.max(1), self.ch_.max(1));
        SelectObject(self.bb_dc, self.bb_bmp);
        GdipCreateFromHDC(self.bb_dc, &mut self.bb_gr);
        GdipSetSmoothingMode(self.bb_gr, 4);
        self.bb_w = self.cw_;
        self.bb_h = self.ch_;
    }
    unsafe fn free_bb(&mut self) {
        if !self.bb_gr.is_null() { GdipDeleteGraphics(self.bb_gr); self.bb_gr = null_mut(); }
        if !self.bb_dc.is_null() { DeleteDC(self.bb_dc); self.bb_dc = null_mut(); }
        if !self.bb_bmp.is_null() { DeleteObject(self.bb_bmp); self.bb_bmp = null_mut(); }
    }
    unsafe fn set_clip(&self, rc: &RECT) {
        SelectClipRgn(self.bb_dc, null_mut());
        IntersectClipRect(self.bb_dc, rc.left, rc.top, rc.right, rc.bottom);
        GdipSetClipRectI(self.bb_gr, rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top, 0);
    }
    unsafe fn inv(&self, r: R) {
        let rc = RECT { left: r.0, top: r.1, right: r.0 + r.2, bottom: r.1 + r.3 };
        InvalidateRect(self.hw, &rc, 0);
    }
    fn item_rect(&self, i: isize) -> Option<R> {
        let it = self.items.get(i as usize)?;
        let m = self.s(6);
        let (l, extra) = if matches!(it.k, K::Toggle(..)) { (self.s(72), 0) } else { (0, 0) };
        Some((it.r.0 - l - m, it.r.1 - self.scroll - m, it.r.2 + l + 2 * m + extra, it.r.3 + 2 * m))
    }
    unsafe fn paint(&self, hdc: HDC, rc: RECT) {
        let (cw, ch) = (self.cw_, self.ch_);
        let (dc, gr) = (self.bb_dc, self.bb_gr);
        let p = self.p;
        self.set_clip(&rc);
        frect(dc, (0, 0, cw, ch), p.bg);
        self.paint_nav(dc, gr);
        if self.query.is_empty() {
            txt(dc, self.f_title, p.text, (self.cx, self.s(62), self.cwid.max(self.s(300)), self.s(48)), page_name(self.page), DT_LEFT);
        }
        let rr = self.reset_rect();
        if self.nav_hot == 101 {
            fill_rr(gr, rr, 4, p.hov, 255);
        }
        reset_icon(gr, rr, p.text, self.k);
        // app icon and name where the system title bar had them
        let icon = LoadImageW(g().hinst, 1 as *const u16, IMAGE_ICON, self.s(16), self.s(16), LR_SHARED);
        DrawIconEx(dc, self.s(16), self.s(16), icon as HICON, self.s(16), self.s(16), 0, null_mut(), DI_NORMAL);
        if self.search_rect().0 > self.s(112) {
            txt(dc, self.f_body, p.text, (self.s(40), self.s(4), self.s(70), self.s(40)), "NiriWin", DT_LEFT);
        }
        for i in 0..3 {
            let r = self.cap_rect(i);
            let hot = self.nav_hot == 102 + i as isize;
            if hot {
                fill_rr(gr, r, 0, if i == 2 { 0xE81123 } else { p.hov }, 255);
            }
            let ic = match i { 0 => '\u{E921}', 1 if IsZoomed(self.hw) != 0 => '\u{E923}', 1 => '\u{E922}', _ => '\u{E8BB}' };
            self.icon(dc, self.f_icon_s, if hot && i == 2 { 0xFFFFFF } else { p.text }, r, ic);
        }
        let q = self.search_rect();
        fill_rr(gr, q, q.3 / 2, p.inp, 255);
        stroke_rr(gr, q, q.3 / 2, p.ctl_s, 255, 1.0);
        self.icon(dc, self.f_icon_s, p.text, (q.0 + self.s(12), q.1, self.s(20), q.3), '\u{E721}');
        if GetFocus() == self.q_edit {
            // the same accent line other focused fields get, in white / text color
            // the bottom slice of the pill, so the line follows its rounded ends
            GdipSetClipRectI(gr, q.0, q.1 + q.3 - self.s(3), q.2, self.s(3), 0);
            fill_rr(gr, q, q.3 / 2, p.text, 255);
            self.set_clip(&rc);
        }
        let (hdr, nw) = (self.hdr(), self.nav_w());
        IntersectClipRect(dc, nw, hdr, cw, ch);
        GdipSetClipRectI(gr, nw, hdr, cw - nw, ch - hdr, 1);
        for it in self.items.iter() {
            let y = it.r.1 - self.scroll - self.shift(it.r.1);
            if y + it.r.3 < rc.top.max(hdr) - self.s(4) || y > rc.bottom + self.s(4) || it.r.0 + it.r.2 < rc.left - self.s(80) || it.r.0 > rc.right + self.s(4) {
                continue;
            }
            // rows of a sliding drawer stay hidden behind the card above them
            let clip = self.rev.filter(|v| it.r.1 >= v.top && it.r.1 < v.top + v.h).map(|v| (v.top - self.scroll).max(hdr));
            if let Some(top) = clip {
                SaveDC(dc);
                IntersectClipRect(dc, nw, top, cw, ch);
                GdipSetClipRectI(gr, nw, top, cw - nw, ch - top, 0);
            }
            self.paint_item(dc, gr, it, (it.r.0, y, it.r.2, it.r.3));
            if clip.is_some() {
                RestoreDC(dc, -1);
                GdipSetClipRectI(gr, nw, hdr, cw - nw, ch - hdr, 0);
            }
        }
        self.set_clip(&rc);
        self.paint_bubble(dc, gr);
        if let Some(th) = self.sb_thumb() {
            fill_rr(gr, th, 3, p.text, 110);
        }
        if self.dirty {
            let b = self.bar_rect();
            let (sv, ca) = self.bar_btns();
            fill_rr(gr, (b.0 - 1, b.1 + 2, b.2 + 2, b.3 + 3), 9, 0x000000, 40);
            fill_rr(gr, b, 8, p.fly, 255);
            stroke_rr(gr, b, 8, p.ctl_s, 255, 1.0);
            txt(dc, self.f_body, p.text, (b.0 + self.s(16), b.1, ca.0 - b.0 - self.s(24), b.3), t("You have unsaved changes", "Есть несохранённые изменения"), DT_LEFT);
            fill_rr(gr, sv, 4, p.accent, 255);
            txt(dc, self.f_body, p.on_acc, sv, t("Save changes", "Сохранить изменения"), DT_CENTER);
            fill_rr(gr, ca, 4, p.ctl, 255);
            stroke_rr(gr, ca, 4, p.ctl_s, 255, 1.0);
            txt(dc, self.f_body, p.text, ca, t("Cancel", "Отмена"), DT_CENTER);
        }
        if let Some(f) = &self.fly {
            self.paint_fly(dc, gr, f);
        }
        BitBlt(hdc, rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top, dc, rc.left, rc.top, SRCCOPY);
    }
    unsafe fn paint_nav(&self, dc: HDC, gr: *mut GpGraphics) {
        let p = self.p;
        let ham = self.ham_rect();
        if self.nav_hot == 100 {
            fill_rr(gr, ham, 4, p.hov, 255);
        }
        self.icon(dc, self.f_icon, p.text, ham, '\u{E700}');
        for i in 0..PAGES {
            let r = self.nav_rect(i);
            if self.page == i {
                fill_rr(gr, r, 4, p.sel, 255);
                fill_rr(gr, (r.0, r.1 + (r.3 - self.s(16)) / 2, self.s(3), self.s(16)), 2, p.accent, 255);
            } else if self.nav_hot == i as isize {
                fill_rr(gr, r, 4, p.hov, 255);
            }
            self.icon(dc, self.f_icon, p.text, (r.0 + self.s(12), r.1, self.s(20), r.3), ICONS[i]);
            if self.nav_open {
                txt(dc, self.f_body, p.text, (r.0 + self.s(44), r.1, r.2 - self.s(48), r.3), page_name(i), DT_LEFT);
            }
        }
    }
    unsafe fn paint_item(&self, dc: HDC, gr: *mut GpGraphics, it: &It, r: R) {
        let p = self.p;
        let idx = (it as *const It as usize - self.items.as_ptr() as usize) / size_of::<It>();
        let hot = self.hot == idx as isize;
        match &it.k {
            K::Card(title, desc, res) => {
                fill_rr(gr, r, 4, p.card, 255);
                stroke_rr(gr, r, 4, p.stroke, 255, 1.0);
                let tw = (r.2 - self.s(32) - *res).max(self.s(80));
                if desc.is_empty() {
                    txt(dc, self.f_body, p.text, (r.0 + self.s(16), r.1, tw, r.3), title, DT_LEFT);
                } else {
                    txt(dc, self.f_body, p.text, (r.0 + self.s(16), r.1 + self.s(11), tw, self.s(22)), title, DT_LEFT);
                    txt(dc, self.f_small, p.sub, (r.0 + self.s(16), r.1 + self.s(34), tw, self.s(18)), desc, DT_LEFT);
                }
            }
            K::Head(s) => txt(dc, self.f_semi, p.text, r, s, DT_LEFT),
            K::Title(s) => txt(dc, self.f_body, p.text, r, s, DT_LEFT),
            K::Lbl(s) => txt(dc, self.f_small, p.sub, r, s, DT_LEFT),
            K::Expand(bit) => self.icon(dc, self.f_icon_s, p.sub, (r.0 + r.2 - self.s(36), r.1, self.s(20), r.3), if self.open & (1 << *bit) != 0 { '\u{E70E}' } else { '\u{E70D}' }),
            K::Toggle(tag, on) => {
                let mixed = matches!(tag, Tag::AnimAll) && self.anim_state() == 1;
                let kn = if hot { self.s(14) } else { self.s(12) };
                let v = self.knobs.iter().find(|k| k.0 == (it.r.0, it.r.1)).map(|k| k.1).unwrap_or_else(|| self.knob_target(tag, *on));
                let (x0, x1) = (r.0 + self.s(4), r.0 + r.2 - self.s(4) - kn - (self.s(14) - kn) / 2);
                let kx = x0 + ((x1 - x0) as f32 * v).round() as i32;
                if mixed {
                    stroke_rr(gr, r, r.3 / 2, p.accent, 255, 1.5);
                    fill_ell(gr, (kx, r.1 + (r.3 - kn) / 2, kn, kn), p.accent, 255);
                } else if *on {
                    fill_rr(gr, r, r.3 / 2, p.accent, 255);
                    fill_ell(gr, (kx, r.1 + (r.3 - kn) / 2, kn, kn), p.on_acc, 255);
                } else {
                    if hot { fill_rr(gr, r, r.3 / 2, p.text, 18); }
                    stroke_rr(gr, r, r.3 / 2, p.text, 170, 1.0);
                    fill_ell(gr, (kx, r.1 + (r.3 - kn) / 2, kn, kn), p.text, 200);
                }
                txt(dc, self.f_body, p.text, (r.0 - self.s(66), r.1, self.s(56), r.3), if mixed { t("Partly", "Часть") } else if *on { t("On", "Вкл") } else { t("Off", "Выкл") }, DT_RIGHT);
            }
            K::Combo(_, opts, sel) => {
                fill_rr(gr, r, 4, if hot { p.ctl_h } else { p.ctl }, 255);
                stroke_rr(gr, r, 4, p.ctl_s, 255, 1.0);
                txt(dc, self.f_body, p.text, (r.0 + self.s(12), r.1, r.2 - self.s(40), r.3), &opts[*sel].1, DT_LEFT);
                self.icon(dc, self.f_icon_s, p.sub, (r.0 + r.2 - self.s(30), r.1, self.s(20), r.3), '\u{E70D}');
            }
            K::Edit(_, h, bad) => {
                fill_rr(gr, r, 4, p.inp, 255);
                stroke_rr(gr, r, 4, if *bad { p.err } else { p.ctl_s }, 255, 1.0);
                if GetFocus() != *h {
                    // drawn here like every other value, so it moves with its card without jitter
                    let mut b = [0u16; 512];
                    GetWindowTextW(*h, b.as_mut_ptr(), 512);
                    txt(dc, self.f_body, p.text, (r.0 + self.s(10), r.1, r.2 - self.s(20), r.3), &from_w(&b), DT_LEFT);
                }
                if GetFocus() == *h {
                    fill_rr(gr, (r.0 + 2, r.1 + r.3 - self.s(2), r.2 - 4, self.s(2)), 1, if *bad { p.err } else { p.accent }, 255);
                }
            }
            K::Color(_, c) => {
                fill_rr(gr, r, 4, *c, 255);
                stroke_rr(gr, r, 4, if hot { p.accent } else { p.ctl_s }, 255, if hot { 2.0 } else { 1.0 });
            }
            K::Hot(a, s) => {
                let active = self.cap == Some((*a, *s));
                fill_rr(gr, r, 4, if hot && !active { p.ctl_h } else { p.ctl }, 255);
                let cur = self.binds.get(*a).and_then(|v| v.get(*s)).cloned().unwrap_or_default();
                // the same combination twice in one context (possible after editing the ini by hand)
                let c = ctx(*a);
                let dup = !cur.is_empty() && self.binds.iter().enumerate().any(|(o, v)| ctx(o) == c
                    && v.iter().take(2).enumerate().any(|(sl, x)| (o, sl) != (*a, *s) && !x.is_empty() && canon_eq(x, &cur, c)));
                stroke_rr(gr, r, 4, if active { p.accent } else if dup { p.err } else { p.ctl_s }, 255, if active || dup { 2.0 } else { 1.0 });
                let (s2, col) = if active { (t("Press keys…", "Нажмите клавиши…").to_string(), p.sub) }
                    else if cur.is_empty() { (t("Not set", "Не задано").to_string(), p.sub) }
                    else { (combo_disp(&cur), if dup { p.err } else { p.text }) };
                txt(dc, self.f_body, col, (r.0 + self.s(10), r.1, r.2 - self.s(20), r.3), &s2, DT_CENTER);
            }
            K::Reset(a) => {
                if hot { fill_rr(gr, r, 4, p.ctl_h, 255); }
                let cur: Vec<String> = self.binds.get(*a).map(|v| v.iter().filter(|s| !s.is_empty()).map(|s| s.to_ascii_lowercase()).collect()).unwrap_or_default();
                let def: Vec<String> = split_combos(&act_def(*a)).iter().map(|s| s.to_ascii_lowercase()).collect();
                reset_icon(gr, r, if cur == def { p.sub } else { p.text }, self.k);
            }
            K::ResetC(tag) => {
                if hot { fill_rr(gr, r, 4, p.ctl_h, 255); }
                let dflt = self.pill_color_default(matches!(tag, Tag::PillBgReset));
                reset_icon(gr, r, if dflt { p.sub } else { p.text }, self.k);
            }
            K::Btn(_, text, ic, acc) => {
                let (f, tc) = if *acc { (if hot { mix(p.accent, p.text, 0.12) } else { p.accent }, p.on_acc) } else { (if hot { p.ctl_h } else { p.ctl }, p.text) };
                fill_rr(gr, r, 4, f, 255);
                if !*acc { stroke_rr(gr, r, 4, p.ctl_s, 255, 1.0); }
                if text.is_empty() {
                    self.icon(dc, self.f_icon, tc, r, *ic);
                } else {
                    // icon + label centered as one group
                    let tw = self.tw(text).min(r.2 - self.s(36));
                    let x = r.0 + (r.2 - tw - self.s(28)) / 2;
                    self.icon(dc, self.f_icon, tc, (x, r.1, self.s(20), r.3), *ic);
                    txt(dc, self.f_body, tc, (x + self.s(28), r.1, tw + self.s(2), r.3), text, DT_LEFT);
                }
            }
        }
    }
    unsafe fn paint_bubble(&self, dc: HDC, gr: *mut GpGraphics) {
        let (a, s) = match self.cap { Some(c) => c, None => return };
        let it = match self.items.iter().find(|i| matches!(i.k, K::Hot(x, y) if x == a && y == s)) { Some(i) => i, None => return };
        let f = (it.r.0, it.r.1 - self.scroll, it.r.2, it.r.3);
        let (msg, col) = if self.cap_err.is_empty() {
            (t("Esc — cancel, Backspace — clear", "Esc — отмена, Backspace — очистить").to_string(), self.p.text)
        } else { (self.cap_err.clone(), self.p.err) };
        // the bubble follows the text of the language; two lines if the window is too narrow
        let max = self.cw_ - self.s(16);
        let mut lines = vec![msg.as_str()];
        if self.tw(&msg) + self.s(32) > max {
            let cut = msg.match_indices(' ').map(|m| m.0).min_by_key(|&n| n.abs_diff(msg.len() / 2));
            if let Some(n) = cut {
                lines = vec![&msg[..n], &msg[n + 1..]];
            }
        }
        let wd = (lines.iter().map(|l| self.tw(l)).max().unwrap_or(0) + self.s(32)).min(max);
        let ht = self.s(12) + lines.len() as i32 * self.s(20);
        let mut by = f.1 - ht - self.s(8);
        if by < self.hdr() { by = f.1 + f.3 + self.s(8); }
        let b = ((f.0 + f.2 - wd).max(self.s(8)), by, wd, ht);
        fill_rr(gr, b, 6, self.p.fly, 255);
        stroke_rr(gr, b, 6, if self.cap_err.is_empty() { self.p.accent } else { self.p.err }, 255, 1.0);
        for (n, line) in lines.iter().enumerate() {
            txt(dc, self.f_body, col, (b.0 + self.s(12), b.1 + self.s(6) + n as i32 * self.s(20), b.2 - self.s(24), self.s(20)), line, DT_LEFT);
        }
    }
    unsafe fn paint_fly(&self, dc: HDC, gr: *mut GpGraphics, f: &Fly) {
        let p = self.p;
        fill_rr(gr, f.r, 8, p.fly, 255);
        stroke_rr(gr, f.r, 8, p.ctl_s, 255, 1.0);
        if f.combo {
            if let K::Combo(_, opts, sel) = &self.items[f.it].k {
                for (j, o) in opts.iter().enumerate() {
                    let rr = (f.r.0 + self.s(4), f.r.1 + self.s(4) + j as i32 * self.s(36), f.r.2 - self.s(8), self.s(34));
                    if f.hot == j as isize { fill_rr(gr, rr, 4, p.hov, 255); }
                    if j == *sel { fill_rr(gr, (rr.0, rr.1 + (rr.3 - self.s(16)) / 2, self.s(3), self.s(16)), 2, p.accent, 255); }
                    txt(dc, self.f_body, p.text, (rr.0 + self.s(12), rr.1, rr.2 - self.s(16), rr.3), &o.1, DT_LEFT);
                }
            }
            return;
        }
        if f.rule {
            crumb("paint:rule_fly");
            let (boxes, add) = self.rule_geo(f);
            let labels = [t("Program", "Программа"), t("Workspace (1–9)", "Рабочая область (1–9)"), t("Monitor", "Монитор"), t("Width / Height, %", "Ширина / Высота, %")];
            let hm = g().mons.len() <= 1;
            for (i, l) in labels.iter().enumerate() {
                if hm && i == 2 { continue; }
                let rr = (f.r.0 + self.s(14), boxes[if i == 3 { 3 } else { i }].1, self.s(150), self.s(32));
                txt(dc, self.f_body, p.text, rr, l, DT_LEFT);
            }
            for (i, b) in boxes.iter().enumerate() {
                if hm && i == 2 { continue; }
                fill_rr(gr, *b, 4, p.inp, 255);
                stroke_rr(gr, *b, 4, if f.bad[i] { p.err } else { p.ctl_s }, 255, 1.0);
                if GetFocus() == f.ed[i] { fill_rr(gr, (b.0 + 2, b.1 + b.3 - self.s(2), b.2 - 4, self.s(2)), 1, if f.bad[i] { p.err } else { p.accent }, 255); }
            }
            let br = self.rule_browse(f);
            fill_rr(gr, br, 4, p.hov, 255);
            stroke_rr(gr, br, 4, p.ctl_s, 255, 1.0);
            // folder icon + label centered, as on the exclusions page
            let label = t("Browse", "Обзор");
            let tw = self.tw(label).min(br.2 - self.s(32));
            let x = br.0 + (br.2 - tw - self.s(24)) / 2;
            self.icon(dc, self.f_icon, p.text, (x, br.1, self.s(20), br.3), '\u{E8B7}');
            txt(dc, self.f_body, p.text, (x + self.s(24), br.1, tw + self.s(2), br.3), label, DT_LEFT);
            fill_rr(gr, add, 4, p.accent, 255);
            txt(dc, self.f_body, p.on_acc, add, t("Add rule", "Добавить правило"), DT_CENTER);
            return;
        }
        let (sv, hue, sw, hb) = self.fly_geo(f);
        // saturation/value square
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = sv.2;
        bmi.bmiHeader.biHeight = -sv.3;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        if f.sv.len() == (sv.2 * sv.3) as usize {
            SetDIBitsToDevice(dc, sv.0, sv.1, sv.2 as u32, sv.3 as u32, 0, 0, 0, sv.3 as u32, f.sv.as_ptr() as *const c_void, &bmi, 0);
        }
        stroke_rr(gr, sv, 3, p.ctl_s, 255, 1.0);
        // hue bar
        let mut bmi2: BITMAPINFO = zeroed();
        bmi2.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi2.bmiHeader.biWidth = hue.2;
        bmi2.bmiHeader.biHeight = -1;
        bmi2.bmiHeader.biPlanes = 1;
        bmi2.bmiHeader.biBitCount = 32;
        if f.bar.len() == hue.2 as usize {
            StretchDIBits(dc, hue.0, hue.1, hue.2, hue.3, 0, 0, hue.2, 1, f.bar.as_ptr() as *const c_void, &bmi2, 0, SRCCOPY);
        }
        stroke_rr(gr, hue, 3, p.ctl_s, 255, 1.0);
        // markers
        let cur = hsv2rgb(f.hsv[0], f.hsv[1], f.hsv[2]);
        let (mx, my) = (sv.0 + (f.hsv[1] * (sv.2 - 1) as f32) as i32, sv.1 + ((1.0 - f.hsv[2]) * (sv.3 - 1) as f32) as i32);
        let m = self.s(8);
        fill_ell(gr, (mx - m - 1, my - m - 1, 2 * m + 2, 2 * m + 2), 0x000000, 160);
        fill_ell(gr, (mx - m, my - m, 2 * m, 2 * m), 0xFFFFFF, 255);
        fill_ell(gr, (mx - m + 2, my - m + 2, 2 * m - 4, 2 * m - 4), cur, 255);
        let hx = hue.0 + (f.hsv[0] / 359.0 * (hue.2 - 1) as f32) as i32;
        let hy = hue.1 + hue.3 / 2;
        fill_ell(gr, (hx - m - 1, hy - m - 1, 2 * m + 2, 2 * m + 2), 0x000000, 160);
        fill_ell(gr, (hx - m, hy - m, 2 * m, 2 * m), 0xFFFFFF, 255);
        fill_ell(gr, (hx - m + 2, hy - m + 2, 2 * m - 4, 2 * m - 4), hsv2rgb(f.hsv[0], 1.0, 1.0), 255);
        // preview + hex box
        fill_rr(gr, sw, 4, cur, 255);
        stroke_rr(gr, sw, 4, p.ctl_s, 255, 1.0);
        fill_rr(gr, hb, 4, p.inp, 255);
        stroke_rr(gr, hb, 4, p.ctl_s, 255, 1.0);
        if GetFocus() == f.hex {
            fill_rr(gr, (hb.0 + 2, hb.1 + hb.3 - self.s(2), hb.2 - 4, self.s(2)), 1, p.accent, 255);
        }
        txt(dc, self.f_body, p.sub, (hb.0 + self.s(10), hb.1, self.s(14), hb.3), "#", DT_LEFT);
    }
}

// ---------- window ----------
static mut CAP_DOWN: i32 = -1;

unsafe extern "system" fn proc_(hw: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // no system title bar: the client area starts at the top edge
    if m == WM_NCCALCSIZE && wp != 0 {
        let rc = &mut (*(lp as *mut NCCALCSIZE_PARAMS)).rgrc[0];
        let top = rc.top;
        let res = DefWindowProcW(hw, m, wp, lp);
        rc.top = top;
        if IsZoomed(hw) != 0 {
            // a maximized window hangs over the screen edge by the frame width
            rc.top += GetSystemMetrics(SM_CYSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
        }
        return res;
    }
    if UI.is_null() {
        return DefWindowProcW(hw, m, wp, lp);
    }
    let u = ui();
    LAST_MSG = (hw as usize, m);
    let (mx, my) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    match m {
        WM_CREATE => {
            u.init(hw);
            0
        }
        WM_NCHITTEST => {
            let res = DefWindowProcW(hw, m, wp, lp);
            if res != HTCLIENT as LRESULT {
                return res;
            }
            let mut p = POINT { x: mx, y: my };
            ScreenToClient(hw, &mut p);
            if p.y < u.s(6) && IsZoomed(hw) == 0 {
                return HTTOP as LRESULT;
            }
            let free = p.y < u.s(48) && u.fly.is_none() && u.cap.is_none() && u.cap_hit(p.x, p.y) < 0
                && !inside(u.search_rect(), p.x, p.y) && !inside(u.ham_rect(), p.x, p.y);
            if free { HTCAPTION as LRESULT } else { res }
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hw, &mut ps);
            if u.ready {
                u.ensure_bb(dc);
                let rc = ps.rcPaint;
                if rc.right > rc.left && rc.bottom > rc.top { u.paint(dc, rc); }
            }
            EndPaint(hw, &ps);
            0
        }
        WM_SIZE => {
            if wp != 1 {
                u.cw_ = (lp & 0xFFFF) as i32;
                u.ch_ = ((lp >> 16) & 0xFFFF) as i32;
                if u.ready {
                    SetTimer(hw, T_SIZE, 50, None);
                    InvalidateRect(hw, null(), 0);
                }
            }
            0
        }
        WM_GETMINMAXINFO => {
            let mi = lp as *mut MINMAXINFO;
            (*mi).ptMinTrackSize = POINT { x: u.s(420), y: u.s(420) };
            0
        }
        WM_DPICHANGED => {
            let r = &*(lp as *const RECT);
            u.k = (wp & 0xFFFF) as f32 / 96.0;
            SetWindowPos(hw, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            u.make_fonts();
            u.rebuild();
            0
        }
        WM_LBUTTONDOWN => { u.lbtn_down(mx, my); 0 }
        WM_LBUTTONUP => { u.lbtn_up(mx, my); 0 }
        WM_MOUSEMOVE => { u.mouse_move(mx, my); 0 }
        0x02A3 => {
            u.tracking = false;
            u.hot = -1;
            u.nav_hot = -1;
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_MOUSEWHEEL => { u.wheel(((wp >> 16) & 0xFFFF) as i16 as i32); 0 }
        WM_COMMAND => {
            match ((wp >> 16) & 0xFFFF) as u32 {
                0x300 => u.edit_changed(lp as HWND),
                0x100 | 0x200 => { u.layout_edits(); InvalidateRect(hw, null(), 0); }
                _ => {}
            }
            0
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            SetTextColor(wp as HDC, cr(u.p.text));
            SetBkColor(wp as HDC, cr(u.p.inp));
            u.inp_brush as LRESULT
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if u.cap.is_some() {
                u.on_cap_key(wp as u32);
                0
            } else {
                if wp as u32 == 0x1B { u.close_fly(); }
                DefWindowProcW(hw, m, wp, lp)
            }
        }
        WM_CHAR | WM_SYSCHAR | WM_DEADCHAR | WM_SYSDEADCHAR | WM_KEYUP | WM_SYSKEYUP if u.cap.is_some() => 0,
        WM_SYSCOMMAND => {
            if wp & 0xFFF0 == SC_KEYMENU as usize { 0 } else { DefWindowProcW(hw, m, wp, lp) }
        }
        WM_TIMER => {
            if wp == T_FRAME {
                u.tick();
            } else if wp == T_RELOAD {
                KillTimer(hw, T_RELOAD);
                reload_config(false);
                if PREVIEW {
                    PREVIEW = false;
                    show_pill();
                }
            } else if wp == T_SIZE {
                KillTimer(hw, T_SIZE);
                u.rebuild();
            } else if wp == T_ERR {
                KillTimer(hw, T_ERR);
                u.cap_err.clear();
                InvalidateRect(hw, null(), 0);
            }
            0
        }
        WM_ACTIVATE => {
            if wp & 0xFFFF == 0 {
                u.end_capture(false);
            } else {
                PostMessageW(g().hmain, WM_FG_EVT, hw as WPARAM, 0);
            }
            DefWindowProcW(hw, m, wp, lp)
        }
        WM_SETTINGCHANGE | 0x031A | 0x0320 => {
            u.refresh_theme(false);
            DefWindowProcW(hw, m, wp, lp)
        }
        WM_CLOSE => {
            u.end_capture(false);
            if u.dirty {
                let r = MessageBoxW(hw, w(t("Save changes before closing?", "Сохранить изменения перед закрытием?")).as_ptr(), w(win_title()).as_ptr(), MB_YESNOCANCEL | MB_ICONQUESTION);
                if r == 2 { return 0; }
                if r == 6 { u.save(); }
            }
            DestroyWindow(hw);
            0
        }
        WM_NCDESTROY => {
            frames_off(F_SET);
            for f in [u.f_body, u.f_small, u.f_semi, u.f_title, u.f_icon, u.f_icon_s] {
                if !f.is_null() { DeleteObject(f); }
            }
            if !u.inp_brush.is_null() { DeleteObject(u.inp_brush); }
            let _ = std::fs::remove_file(from_w(&TMP));
            u.free_bb();
            PostMessageW(g().hmain, WM_SCAN_REQ, 0, 0);
            let b = Box::from_raw(UI);
            UI = null_mut();
            drop(b);
            DefWindowProcW(hw, m, wp, lp)
        }
        _ => DefWindowProcW(hw, m, wp, lp),
    }
}

pub unsafe fn open() {
    if !UI.is_null() {
        let hw = ui().hw;
        ShowWindow(hw, SW_RESTORE);
        SetForegroundWindow(hw);
        return;
    }
    mark_done();
    gdip_init();
    {
        let p = std::env::temp_dir().join("NiriWin.ini.tmp").to_string_lossy().into_owned();
        TMP = w(&p);
        if std::fs::copy(from_w(&g().ini), &p).is_err() { let _ = std::fs::write(&p, ""); }
    }
    let hi = g().hinst;
    let cls = w("NiriWinSettings");
    let mut wc: WNDCLASSW = zeroed();
    wc.lpfnWndProc = Some(proc_);
    wc.hInstance = hi;
    wc.lpszClassName = cls.as_ptr();
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    wc.hIcon = LoadIconW(hi, 1usize as *const u16);
    RegisterClassW(&wc);
    UI = Box::into_raw(Box::new(Ui::new()));
    let k = GetDpiForSystem() as f32 / 96.0;
    let (ww, hh) = ((1100.0 * k) as i32, (740.0 * k) as i32);
    let (sx, sy) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    let (ww, hh) = (ww.min(sx - 40), hh.min(sy - 80));
    let hw = CreateWindowExW(0, cls.as_ptr(), w(win_title()).as_ptr(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                             (sx - ww) / 2, (sy - hh) / 2, ww, hh, null_mut(), null_mut(), hi, null());
    if hw.is_null() {
        drop(Box::from_raw(UI));
        UI = null_mut();
        return;
    }
    SetWindowPos(hw, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
    MIRRORED = false;
    let u = ui();
    u.ready = true;
    u.rebuild();
    ShowWindow(hw, SW_SHOW);
    SetForegroundWindow(hw);
    PostMessageW(g().hmain, WM_SCAN_REQ, 0, 0);
}

