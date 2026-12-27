// NiriWin - scrollable tiling window manager for Windows (Niri-style), Rust port.
#![cfg_attr(not(test), windows_subsystem = "windows")]
#![allow(static_mut_refs, non_snake_case, clippy::missing_safety_doc)]

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::Devices::Display::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Media::timeBeginPeriod;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Performance::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::System::WindowsProgramming::*;
use windows_sys::Win32::UI::Accessibility::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod settings;
mod extra;
mod rules;
mod recover;
mod calc;
mod history;
mod update;
mod anim;
mod pill;
mod layout;
mod overview;
use anim::*;
use calc::{ease, spring_to};
use layout::*;
use overview::*;
use pill::*;
static mut CRUMB: &str = ""; // where we are, for the crash log
static mut LAST_MSG: (usize, u32) = (0, 0); // last message of the settings window
fn crumb(s: &'static str) {
    unsafe { CRUMB = s; }
}
use rules::Rule;

// (ini code, Windows primary language id, own name); 0 = English, 1 = Russian,
// the rest follow the column order of lang.tsv
pub(crate) const LANGS: [(&str, u16, &str); 10] = [
    ("en", 0x09, "English"), ("ru", 0x19, "Русский"), ("zh", 0x04, "中文"), ("hi", 0x39, "हिन्दी"),
    ("es", 0x0A, "Español"), ("ar", 0x01, "العربية"), ("fr", 0x0C, "Français"), ("bn", 0x45, "বাংলা"),
    ("pt", 0x16, "Português"), ("ur", 0x20, "اردو"),
];
static mut LANG: usize = 0;
static mut THEME: u8 = 0; // 0 system, 1 light, 2 dark
static mut CAPTURING: bool = false;
fn t(en: &'static str, ru: &'static str) -> &'static str {
    match unsafe { LANG } {
        0 => en,
        1 => ru,
        n => translate(en, n).unwrap_or(en),
    }
}

pub(crate) fn rtl_lang() -> bool {
    matches!(LANGS[unsafe { LANG }].0, "ar" | "ur")
}

fn translate(en: &str, lang: usize) -> Option<&'static str> {
    include_str!("lang.tsv").lines().find_map(|line| {
        let mut f = line.split('\t');
        if f.next() == Some(en) { f.nth(lang - 2) } else { None }
    })
}

// for built strings; a trailing number is kept: "Switch to workspace 3"
pub(crate) fn loc(en: &str, ru: &str) -> String {
    let n = unsafe { LANG };
    if n == 1 {
        return ru.to_string();
    }
    if n > 1 {
        if let Some(x) = translate(en, n) {
            return x.to_string();
        }
        if let Some((head, num)) = en.rsplit_once(' ') {
            if let Some(x) = translate(head, n) {
                return format!("{x} {num}");
            }
        }
    }
    en.to_string()
}

const WM_TRAY: u32 = WM_APP + 1;
const WM_SCAN_REQ: u32 = WM_APP + 2;
const WM_FG_EVT: u32 = WM_APP + 3;
const WM_DRAG_BEGIN: u32 = WM_APP + 4;
const WM_DRAG_END: u32 = WM_APP + 5;
const WM_WHEEL: u32 = WM_APP + 6;
const M_RELOAD: usize = 203;
const M_TOGGLE: usize = 201;
const M_AUTOSTART: usize = 204;
const M_EXIT: usize = 207;
const M_SETTINGS: usize = 208;
const M_APPLY_RULES: usize = 209;
const T_ANIM: usize = 1;
const T_SCAN: usize = 2;
const T_POLL: usize = 3;
const T_PILL: usize = 4;
const T_BORDER: usize = 5;
const T_DRAG: usize = 6;
const T_FFM: usize = 7;
const NWS: usize = 9;
const A_FOCUS_LEFT: usize = 0;
const A_FOCUS_RIGHT: usize = 1;
const A_MOVE_COL_LEFT: usize = 2;
const A_MOVE_COL_RIGHT: usize = 3;
const A_CYCLE_WIDTH: usize = 4;
const A_FLOAT: usize = 5;
const A_WS1: usize = 6;
const A_MV1: usize = 15;
const A_MINIMIZE: usize = 24;
const A_CLOSE: usize = 25;
const A_CYCLE_HEIGHT: usize = 26;
const A_FOCUS_MON_L: usize = 27;
const A_FOCUS_MON_R: usize = 28;
const A_MOVE_MON_L: usize = 29;
const A_MOVE_MON_R: usize = 30;
const A_MAXIMIZE: usize = 31;
const A_CENTER: usize = 32;
const A_FOCUS_UP: usize = 33;
const A_FOCUS_DOWN: usize = 34;
const A_EXPEL_L: usize = 35;
const A_EXPEL_R: usize = 36;
const A_CONSUME_L: usize = 37;
const A_CONSUME_R: usize = 38;
const A_FULLSCREEN: usize = 39;
const A_FIRST: usize = 41;
const A_LAST: usize = 42;
const A_MOVE_FIRST: usize = 43;
const A_MOVE_LAST: usize = 44;
const A_MOVE_UP: usize = 45;
const A_MOVE_DOWN: usize = 46;
const A_OVERVIEW: usize = 47;
const A_WS_UP: usize = 48;
const A_WS_DOWN: usize = 49;
const A_RESET_H: usize = 50;
const A_W_INC: usize = 51;
const A_W_DEC: usize = 52;
const A_H_INC: usize = 53;
const A_H_DEC: usize = 54;
const A_WSN1: usize = 55;
const A_COUNT: usize = 64;
// extra "actions" that are not global hotkeys: overview keys and mouse bindings (configurable in the settings UI too)
const A_OVK: usize = 64; // 64..=68: select, up, down, left, right (overview window keys)
const A_OVK_N: usize = 5;
const A_TABS: usize = 69; // toggle tabs in the focused column
const A_HELP: usize = 70; // hotkey cheat sheet
const A_OV_KILL: usize = 71; // overview: close the selected window
const A_OV_SEARCH: usize = 72; // overview: search by title
const A_UNDO: usize = 73; // put the last moved window back
const A_TOTAL: usize = 74;
const OK_SELECT: u8 = 0;
const OK_UP: u8 = 1;
const OK_DOWN: u8 = 2;
const OK_LEFT: u8 = 3;
const OK_RIGHT: u8 = 4;
const OK_KILL: u8 = 5;
const OK_SEARCH: u8 = 6;
const MA_MOVE: u8 = 0; // drag a window
const MA_RESIZE: u8 = 1; // resize a floating window
const MA_WS_WHEEL: u8 = 2; // switch workspaces
const MA_STRIP_WHEEL: u8 = 3; // scroll the strip horizontally
const MA_OV_SELECT: u8 = 4;
const MA_OV_WS: u8 = 5;
const MA_OV_STRIP: u8 = 6;
const MA_OV_KILL: u8 = 7; // middle button: close the window under the cursor

const IGN_CLS: [&str; 13] = [
    "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Progman", "WorkerW", "Windows.UI.Core.CoreWindow",
    "NotifyIconOverflowWindow", "TopLevelWindowForOverflowXamlIsland", "XamlExplorerHostIslandWindow",
    "ForegroundStaging", "MultitaskingViewFrame", "TaskListThumbnailWnd", "#32768", "NiriWinPopup",
];

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn from_w(b: &[u16]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}

#[derive(Clone, Copy, Default)]
struct Rgb {
    r: i32,
    g: i32,
    b: i32,
}

#[derive(Clone, Copy)]
struct Win {
    h: HWND,
    cx: f64, cy: f64, cw: f64, ch: f64,
    vx: f64, vy: f64, vw: f64, vh: f64,
    tx: f64, ty: f64, tw: f64, th: f64,
    il: i32, it: i32, ir: i32, ib: i32,
    ax: i32, ay: i32, aw: i32, ah: i32,
    applied: bool,
    hf: f64,
    nob: bool,
    fresh: bool,
    fs: u8,
    minh: f64,
    zm: bool, sk: bool, chk_t: u64, // cached IsZoomed / skip state, refreshed every 150 ms
}

#[derive(Clone)]
struct Col {
    w: Vec<Win>,
    focus: usize,
    frac: f64,
    prevfrac: f64,
    tabs: bool,
}

#[derive(Default)]
struct Ws {
    cols: Vec<Col>,
    fcol: usize,
    view: f64,
    free: bool,
    center: bool,
}

struct Mon {
    hmon: HMONITOR,
    id: String, // hardware path, survives rearranging and unplugging
    rc: RECT,
    wa: RECT,
    ws: Vec<Ws>,
    cur: usize,
    cam_y: f64,
    cam_t: f64,
    cam_v: f64,
}

struct Cfg {
    gap: i32,
    outer: i32,
    center_always: bool,
    next_to_active: bool,
    max_stack: usize,
    defw: f64,
    presets: Vec<f64>,
    anim: bool,
    anim_win: bool,
    anim_ws: bool,
    anim_ov: bool,
    spring: bool,
    ffm: bool,
    ws_names: Vec<String>,
    speed: f64,
    ign_exe: String,
    ign_cls: String,
    remember_pos: bool,
    remember_width: bool,
    bcol: Rgb,
    bwidth: i32,
    op_act: i32,   // opacity of the active window, 0..100
    op_inact: i32, // opacity of the other windows, 0..100
    bg: Rgb,
    border: Rgb,
    text: Rgb,
    accent: Rgb,
    dots: Rgb,
    divider: Rgb,
    badge: Rgb,
    opacity: i32,
    duration: u32,
    heights: Vec<f64>,
    rules: Vec<Rule>,
    edge: i32,
    edge_speed: f64,
    wheel: f64,
    ov_keys: Vec<(u32, u32, u8)>,   // (mods, vk, OK_*)
    mouse: Vec<(u32, u8, u8)>,      // (mods, trigger 1=L 2=R 3=M 4=wheel, MA_*)
}

#[derive(PartialEq, Clone, Copy)]
struct PillSt {
    on: i32,
    mon: usize,
    ws: usize,
    cnt: i32,
    act: i32,
    pct: i32,
    hpct: i32,
    wa: i32,
}

#[derive(Clone, Copy)]
struct Drag {
    h: HWND,
    dx: i32,
    dy: i32,
    kind: u8,
    ex: i8,
    ey: i8,
    rx: i32,
    ry: i32,
    rw: i32,
    rh: i32,
    edge_t: u32,
}

struct State {
    mons: Vec<Mon>,
    fm: usize,
    floats: Vec<HWND>,
    minimized: Vec<(HWND, usize, usize, usize, f64)>,
    enabled: bool,
    cfg: Cfg,
    binds: Vec<(u32, u32, usize)>,
    hmain: HWND,
    hpill: HWND,
    hborder: HWND,
    hinst: HINSTANCE,
    ini: Vec<u16>,
    qf: i64,
    qlast: i64,
    anim_on: bool,
    pill_visible: bool,
    pill_st: PillSt,
    b_target: HWND,
    b_rect: RECT,
    b_w: i32,
    b_brush: HBRUSH,
    hk_off: bool,
    hk_max: bool,
    tb_created: u32,
    hooks: Vec<HWINEVENTHOOK>,
    hmouse: HHOOK,
    drag: Option<Drag>,
    drag_down: bool,
    hook_pt: POINT,
    drag_btn: u8,
    ov: HWND,
    ov_thumbs: Vec<isize>,
    ov_items: Vec<(RECT, usize, usize, HWND)>,
    ov_rows: Vec<(RECT, usize, usize)>,
}

static mut G: Option<State> = None;
fn g() -> &'static mut State {
    unsafe { G.as_mut().unwrap() }
}

// ---------- action names ----------
fn act_name(i: usize) -> String {
    match i {
        73 => "undo_move".into(),
        0 => "focus_column_left".into(),
        1 => "focus_column_right".into(),
        2 => "move_column_left".into(),
        3 => "move_column_right".into(),
        4 => "cycle_column_width".into(),
        5 => "toggle_floating".into(),
        6..=14 => format!("workspace_{}", i - 5),
        15..=23 => format!("move_to_workspace_{}", i - 14),
        24 => "minimize_window".into(),
        25 => "close_window".into(),
        26 => "cycle_window_height".into(),
        27 => "focus_monitor_left".into(),
        28 => "focus_monitor_right".into(),
        29 => "move_window_to_monitor_left".into(),
        30 => "move_window_to_monitor_right".into(),
        31 => "maximize_column".into(),
        32 => "center_column".into(),
        33 => "focus_window_up".into(),
        34 => "focus_window_down".into(),
        35 => "expel_window_left".into(),
        36 => "expel_window_right".into(),
        37 => "consume_window_left".into(),
        38 => "consume_window_right".into(),
        39 => "fullscreen_window".into(),
        40 => "fullscreen_monitor".into(),
        41 => "focus_column_first".into(),
        42 => "focus_column_last".into(),
        43 => "move_column_to_first".into(),
        44 => "move_column_to_last".into(),
        45 => "move_window_up".into(),
        46 => "move_window_down".into(),
        47 => "toggle_overview".into(),
        48 => "move_workspace_up".into(),
        49 => "move_workspace_down".into(),
        50 => "reset_window_height".into(),
        51 => "width_increase".into(),
        52 => "width_decrease".into(),
        53 => "height_increase".into(),
        55..=63 => format!("move_workspace_to_{}", i - 54),
        64 => "select".into(),
        65 => "up".into(),
        66 => "down".into(),
        67 => "left".into(),
        68 => "right".into(),
        69 => "toggle_tabs".into(),
        70 => "show_hotkeys".into(),
        71 => "close_window".into(),
        72 => "search".into(),
        _ => "height_decrease".into(),
    }
}
pub(crate) fn act_sec(i: usize) -> &'static str {
    match i {
        64..=68 | 71 | 72 => "overview_binds",
        _ => "binds",
    }
}
fn act_def(i: usize) -> String {
    match i {
        73 => "Alt+Z".into(),
        0 => "Alt+Left, Alt+H".into(),
        1 => "Alt+Right, Alt+L".into(),
        2 => "Alt+Shift+Left, Alt+Shift+H".into(),
        3 => "Alt+Shift+Right, Alt+Shift+L".into(),
        4 => "Alt+R".into(),
        5 => "Alt+V".into(),
        6..=14 => format!("Alt+{}", i - 5),
        15..=23 => format!("Alt+Shift+{}", i - 14),
        24 => "Alt+E".into(),
        25 => "Alt+Q".into(),
        26 => "Alt+Shift+R".into(),
        27 => "Alt+Ctrl+Left, Alt+Ctrl+H".into(),
        28 => "Alt+Ctrl+Right, Alt+Ctrl+L".into(),
        29 => "Alt+Shift+Ctrl+Left, Alt+Shift+Ctrl+H".into(),
        30 => "Alt+Shift+Ctrl+Right, Alt+Shift+Ctrl+L".into(),
        31 => "Alt+F".into(),
        32 => "Alt+C".into(),
        33 => "Alt+Up, Alt+K".into(),
        34 => "Alt+Down, Alt+J".into(),
        35 => "Alt+Shift+LeftBracket".into(),
        36 => "Alt+Shift+RightBracket".into(),
        37 => "Alt+LeftBracket".into(),
        38 => "Alt+RightBracket".into(),
        39 => "Alt+Shift+F".into(),
        40 => "".into(),
        41 => "Alt+,".into(),
        42 => "Alt+.".into(),
        43 => "Alt+Shift+,".into(),
        44 => "Alt+Shift+.".into(),
        45 => "Alt+Shift+Up, Alt+Shift+K".into(),
        46 => "Alt+Shift+Down, Alt+Shift+J".into(),
        47 => "Alt+O".into(),
        48 => "Alt+Ctrl+,".into(),
        49 => "Alt+Ctrl+.".into(),
        50 => "Alt+Ctrl+R".into(),
        51 => "Alt+Equal".into(),
        52 => "Alt+Minus".into(),
        53 => "Alt+Shift+Equal".into(),
        55..=63 => format!("Alt+Ctrl+{}", i - 54),
        64 => "Enter".into(),
        65 => "Up, K".into(),
        66 => "Down, J".into(),
        67 => "Left, H".into(),
        68 => "Right, L".into(),
        69 => "Alt+T".into(),
        70 => "Alt+F1".into(),
        71 => "Delete".into(),
        72 => "Slash".into(),
        _ => "Alt+Shift+Minus".into(),
    }
}

// ---------- helpers ----------
unsafe fn class_of(h: HWND) -> String {
    let mut b = [0u16; 128];
    GetClassNameW(h, b.as_mut_ptr(), 128);
    from_w(&b)
}

fn list_has(list: &str, item: &str) -> bool {
    !item.is_empty() && list.split(',').any(|x| x.trim().eq_ignore_ascii_case(item))
}

unsafe fn exe_name(h: HWND) -> String {
    let mut pid = 0u32;
    GetWindowThreadProcessId(h, &mut pid);
    let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if p.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 520];
    let mut sz = 520u32;
    let mut out = String::new();
    if QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut sz) != 0 {
        let full = from_w(&buf);
        out = full.rsplit('\\').next().unwrap_or("").to_string();
    }
    CloseHandle(p);
    out
}

unsafe fn cloaked(h: HWND) -> bool {
    let mut c: u32 = 0;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as _, &mut c as *mut u32 as *mut _, 4) >= 0 && c != 0
}

unsafe fn alive(h: HWND) -> bool {
    IsWindow(h) != 0 && IsWindowVisible(h) != 0 && IsIconic(h) == 0 && !cloaked(h)
}

unsafe fn is_shell_wnd(h: HWND) -> bool {
    if h.is_null() {
        return true;
    }
    let c = class_of(h);
    c == "Progman" || c == "WorkerW" || c == "Shell_TrayWnd"
}

unsafe fn fullscreen(h: HWND) -> bool {
    if h.is_null() {
        return false;
    }
    let mut r: RECT = zeroed();
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    // visible frame (without the invisible resize borders), so a full-width tiled window isn't mistaken for fullscreen
    if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut r as *mut RECT as *mut core::ffi::c_void, size_of::<RECT>() as u32) != 0 {
        GetWindowRect(h, &mut r);
    }
    GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi) != 0
        && r.left <= mi.rcMonitor.left && r.top <= mi.rcMonitor.top
        && r.right >= mi.rcMonitor.right && r.bottom >= mi.rcMonitor.bottom
}

fn find_all(h: HWND) -> Option<(usize, usize, usize, usize)> {
    if h.is_null() {
        return None;
    }
    let s = g();
    for (m, mon) in s.mons.iter().enumerate() {
        for k in 0..NWS {
            for (c, col) in mon.ws[k].cols.iter().enumerate() {
                for (i, win) in col.w.iter().enumerate() {
                    if win.h == h {
                        return Some((m, k, c, i));
                    }
                }
            }
        }
    }
    None
}

fn mon_idx(hm: HMONITOR) -> usize {
    g().mons.iter().position(|m| m.hmon == hm).unwrap_or(0)
}
unsafe fn mon_of_win(h: HWND) -> usize {
    mon_idx(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST))
}
unsafe fn mon_at(p: POINT) -> usize {
    mon_idx(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST))
}
fn mon_hs(m: usize) -> f64 {
    let wa = g().mons[m].wa;
    (wa.bottom - wa.top) as f64
}
fn has_neighbor(mi: usize, right: bool) -> bool {
    let ms = &g().mons;
    let r = ms[mi].rc;
    ms.iter().enumerate().any(|(j, o)| {
        j != mi && o.rc.top < r.bottom && o.rc.bottom > r.top
            && if right { o.rc.left >= r.right - 1 } else { o.rc.right <= r.left + 1 }
    })
}
fn col_geom(m: usize, k: usize) -> (Vec<f64>, Vec<f64>) {
    let s = g();
    let wa = s.mons[m].wa;
    let avail = (wa.right - wa.left) as f64 - 2.0 * s.cfg.outer as f64;
    let fracs: Vec<f64> = s.mons[m].ws[k].cols.iter().map(|c| c.frac).collect();
    let (sx, cw, _) = calc::col_widths(&fracs, avail, s.cfg.gap as f64);
    (sx, cw)
}
unsafe fn mon_id(hmon: HMONITOR) -> String {
    let mut mi: MONITORINFOEXW = zeroed();
    mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(hmon, &mut mi as *mut _ as *mut MONITORINFO) == 0 {
        return String::new();
    }
    let mut dd: DISPLAY_DEVICEW = zeroed();
    dd.cb = size_of::<DISPLAY_DEVICEW>() as u32;
    // flag 1 = EDD_GET_DEVICE_INTERFACE_NAME: \\?\DISPLAY#model#instance#{class}
    let path = if EnumDisplayDevicesW(mi.szDevice.as_ptr(), 0, &mut dd, 1) != 0 { from_w(&dd.DeviceID) } else { String::new() };
    let p = path.trim_start_matches(r"\\?\");
    let p = p.split("#{").next().unwrap_or("").replace('=', "_");
    if p.is_empty() { from_w(&mi.szDevice) } else { p }
}

// workspace names of the connected monitors; old position-based keys are moved to the monitor they sit on now
// Real monitor name from its EDID in the registry ("DELL U2723QE"); "" when unknown.
// `id` is the hardware path made by mon_id: DISPLAY#<model>#<instance>.
unsafe fn edid_name(id: &str) -> String {
    let parts: Vec<&str> = id.split('#').collect();
    if parts.len() < 3 || !parts[0].eq_ignore_ascii_case("DISPLAY") {
        return String::new();
    }
    let path = format!("SYSTEM\\CurrentControlSet\\Enum\\DISPLAY\\{}\\{}\\Device Parameters", parts[1], parts[2]);
    let mut k: HKEY = null_mut();
    if RegOpenKeyExW(HKEY_LOCAL_MACHINE, w(&path).as_ptr(), 0, KEY_READ, &mut k) != 0 {
        return String::new();
    }
    let mut buf = [0u8; 512];
    let mut n = buf.len() as u32;
    let ok = RegQueryValueExW(k, w("EDID").as_ptr(), null(), null_mut(), buf.as_mut_ptr(), &mut n) == 0;
    RegCloseKey(k);
    if ok { calc::edid_name(&buf[..(n as usize).min(buf.len())]) } else { String::new() }
}

// Windows' own friendly name of every active display (what Settings > Display shows),
// as (GDI device name like "\\.\DISPLAY1", name).
unsafe fn display_names() -> Vec<(String, String)> {
    let (mut np, mut nm) = (0u32, 0u32);
    if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != 0 {
        return Vec::new();
    }
    let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![zeroed(); np as usize];
    let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![zeroed(); nm as usize];
    if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), null_mut()) != 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for p in paths.iter().take(np as usize) {
        let mut src: DISPLAYCONFIG_SOURCE_DEVICE_NAME = zeroed();
        src.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: p.sourceInfo.adapterId,
            id: p.sourceInfo.id,
        };
        if DisplayConfigGetDeviceInfo(&mut src.header) != 0 {
            continue;
        }
        let mut tgt: DISPLAYCONFIG_TARGET_DEVICE_NAME = zeroed();
        tgt.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: p.targetInfo.adapterId,
            id: p.targetInfo.id,
        };
        if DisplayConfigGetDeviceInfo(&mut tgt.header) != 0 {
            continue;
        }
        out.push((from_w(&src.viewGdiDeviceName), from_w(&tgt.monitorFriendlyDeviceName)));
    }
    out
}

fn generic_name(n: &str) -> bool {
    let l = n.to_lowercase();
    l.contains("generic") || l.contains("pnp") || l.contains("универсальный")
}

// Name of monitor `m`: Windows' friendly name, else the EDID name, else "" (unknown).
unsafe fn mon_name_raw(m: usize, table: &[(String, String)]) -> String {
    let mon = &g().mons[m];
    let mut mi: MONITORINFOEXW = zeroed();
    mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let gdi = if GetMonitorInfoW(mon.hmon, &mut mi as *mut _ as *mut MONITORINFO) != 0 { from_w(&mi.szDevice) } else { String::new() };
    let friendly = table.iter().find(|(d, _)| d.eq_ignore_ascii_case(&gdi)).map(|x| x.1.trim().to_string()).unwrap_or_default();
    let edid = edid_name(&mon.id);
    let cands = [friendly, edid];
    if let Some(c) = cands.iter().find(|c| !c.is_empty() && !generic_name(c)) {
        return c.clone();
    }
    cands.iter().find(|c| !c.is_empty()).cloned().unwrap_or_default()
}

// Title for monitor `m` in the UI: its real name, "Monitor N" when Windows does not report one.
// Identical models get " (1)", " (2)" ... so they can be told apart.
pub(crate) unsafe fn mon_title(m: usize) -> String {
    let table = display_names();
    let names: Vec<String> = (0..g().mons.len()).map(|i| mon_name_raw(i, &table)).collect();
    let mine = match names.get(m) {
        Some(n) if !n.is_empty() => n.clone(),
        _ => return format!("{} {}", t("Monitor", "Монитор"), m + 1),
    };
    let same: Vec<usize> = (0..names.len()).filter(|&i| names[i] == mine).collect();
    if same.len() > 1 { format!("{} ({})", mine, same.iter().position(|&i| i == m).unwrap_or(0) + 1) } else { mine }
}

unsafe fn load_names() {
    let s = g();
    let ini = s.ini.clone();
    let sec = w("workspace_names");
    let mut names = vec![String::new(); MAX_MON * NWS];
    for (m, mon) in s.mons.iter().enumerate().take(MAX_MON) {
        for k in 1..=NWS {
            let key = format!("{}.{}", mon.id, k);
            let mut v = gp_str("workspace_names", &key, "\u{1}", &ini);
            if v == "\u{1}" {
                let old = ws_name_key(m, k);
                v = gp_str("workspace_names", &old, "", &ini);
                if !v.is_empty() {
                    WritePrivateProfileStringW(sec.as_ptr(), w(&key).as_ptr(), w(&v).as_ptr(), ini.as_ptr());
                    WritePrivateProfileStringW(sec.as_ptr(), w(&old).as_ptr(), null(), ini.as_ptr());
                }
            }
            names[m * NWS + k - 1] = v.trim().to_string();
        }
    }
    s.cfg.ws_names = names;
}

fn new_mon(hmon: HMONITOR, rc: RECT, wa: RECT) -> Mon {
    Mon { hmon, id: String::new(), rc, wa, ws: (0..NWS).map(|_| Ws::default()).collect(), cur: 0, cam_y: 0.0, cam_t: 0.0, cam_v: 0.0 }
}
unsafe extern "system" fn mon_cb(hm: HMONITOR, _dc: HDC, _r: *mut RECT, l: LPARAM) -> BOOL {
    let v = &mut *(l as *mut Vec<(HMONITOR, RECT, RECT)>);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hm, &mut mi) != 0 {
        v.push((hm, mi.rcMonitor, mi.rcWork));
    }
    1
}
unsafe fn update_ids() {
    let mut changed = false;
    for m in g().mons.iter_mut() {
        let id = mon_id(m.hmon);
        changed |= id != m.id;
        m.id = id;
    }
    if changed {
        load_names();
    }
}

unsafe fn refresh_monitors() {
    let mut v: Vec<(HMONITOR, RECT, RECT)> = Vec::new();
    EnumDisplayMonitors(null_mut(), null(), Some(mon_cb), &mut v as *mut _ as LPARAM);
    if v.is_empty() {
        return;
    }
    v.sort_by_key(|m| (m.1.left, m.1.top));
    let s = g();
    let same = s.mons.len() == v.len() && s.mons.iter().zip(v.iter()).all(|(a, b)| a.hmon == b.0);
    if same {
        for (m, n) in s.mons.iter_mut().zip(v.iter()) {
            m.rc = n.1;
            m.wa = n.2;
        }
        update_ids();
        return;
    }
    let mut old = std::mem::take(&mut s.mons);
    let mut new: Vec<Mon> = Vec::new();
    for n in v.iter() {
        if let Some(p) = old.iter().position(|o| o.hmon == n.0) {
            let mut m = old.remove(p);
            m.rc = n.1;
            m.wa = n.2;
            new.push(m);
        } else {
            new.push(new_mon(n.0, n.1, n.2));
        }
    }
    for o in old {
        for (k, ws) in o.ws.into_iter().enumerate() {
            let t = &mut new[0].ws[k];
            for col in ws.cols {
                t.cols.push(col);
            }
            t.free = false;
        }
    }
    s.mons = new;
    update_ids();
    s.fm = s.fm.min(s.mons.len() - 1);
    for m in s.mons.iter_mut() {
        for ws in m.ws.iter_mut() {
            for c in ws.cols.iter_mut() {
                for w in c.w.iter_mut() {
                    w.applied = false;
                }
            }
        }
    }
}
unsafe fn rule_for(h: HWND) -> Option<Rule> {
    let s = g();
    if s.cfg.rules.is_empty() {
        return None;
    }
    rules::find(&s.cfg.rules, &exe_name(h)).cloned()
}

unsafe fn manageable(h: HWND) -> bool {
    let s = g();
    if IsWindow(h) == 0 || IsWindowVisible(h) == 0 || h == s.hmain || IsIconic(h) != 0 {
        return false;
    }
    if !GetWindow(h, GW_OWNER).is_null() {
        return false;
    }
    let st = GetWindowLongW(h, GWL_STYLE) as u32;
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    if st & WS_THICKFRAME == 0 || st & WS_CHILD != 0 {
        return false;
    }
    if ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 {
        return false;
    }
    if cloaked(h) || GetWindowTextLengthW(h) <= 0 {
        return false;
    }
    if s.floats.contains(&h) {
        return false;
    }
    let cls = class_of(h);
    if IGN_CLS.contains(&cls.as_str()) || list_has(&s.cfg.ign_cls, &cls) {
        return false;
    }
    !list_has(&s.cfg.ign_exe, &exe_name(h))
}

// ---------- error log ----------
// NiriWin.log next to the exe
// no log file is written
fn log_line(_msg: &str) {}

// ---------- config ----------
// initial settings: the single source of default values
pub(crate) const DEFAULT_INI: &str = include_str!("default.ini");
fn default_value(sec: &str, key: &str) -> Option<&'static str> {
    let mut cur = "";
    for line in DEFAULT_INI.lines().map(str::trim) {
        if let Some(s) = line.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
            cur = s;
        } else if !line.starts_with('#') && cur.eq_ignore_ascii_case(sec) {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    return Some(v.trim());
                }
            }
        }
    }
    None
}

unsafe fn gp_str(sec: &str, key: &str, def: &str, ini: &[u16]) -> String {
    let def = default_value(sec, key).unwrap_or(def);
    let mut b = [0u16; 512];
    GetPrivateProfileStringW(w(sec).as_ptr(), w(key).as_ptr(), w(def).as_ptr(), b.as_mut_ptr(), 512, ini.as_ptr());
    from_w(&b)
}
unsafe fn gp_int(sec: &str, key: &str, def: i32, ini: &[u16]) -> i32 {
    let def = default_value(sec, key).and_then(|v| v.parse().ok()).unwrap_or(def);
    GetPrivateProfileIntW(w(sec).as_ptr(), w(key).as_ptr(), def, ini.as_ptr()) as i32
}
unsafe fn gp_col(sec: &str, key: &str, def: &str, ini: &[u16]) -> Rgb {
    let s = gp_str(sec, key, def, ini);
    let v = u32::from_str_radix(s.trim().trim_start_matches('#'), 16).unwrap_or(0);
    Rgb { r: ((v >> 16) & 255) as i32, g: ((v >> 8) & 255) as i32, b: (v & 255) as i32 }
}

fn key_from_name(t: &str) -> u32 {
    let u = t.to_ascii_uppercase();
    if u.len() == 1 {
        let c = u.as_bytes()[0];
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            return c as u32;
        }
    }
    if u.starts_with('F') && u.len() >= 2 && u.len() <= 3 {
        if let Ok(n) = u[1..].parse::<u32>() {
            if (1..=24).contains(&n) {
                return VK_F1 as u32 + n - 1;
            }
        }
    }
    let v = match u.as_str() {
        "LEFT" => VK_LEFT, "RIGHT" => VK_RIGHT, "UP" => VK_UP, "DOWN" => VK_DOWN,
        "HOME" => VK_HOME, "END" => VK_END, "PAGEUP" => VK_PRIOR, "PAGEDOWN" => VK_NEXT,
        "SPACE" => VK_SPACE, "ENTER" => VK_RETURN, "TAB" => VK_TAB, "ESCAPE" => VK_ESCAPE,
        "BACKSPACE" => VK_BACK, "DELETE" => VK_DELETE, "INSERT" => VK_INSERT,
        "COMMA" | "," => VK_OEM_COMMA, "PERIOD" | "." => VK_OEM_PERIOD, "MINUS" => VK_OEM_MINUS,
        "EQUAL" => VK_OEM_PLUS, "SEMICOLON" => VK_OEM_1, "SLASH" => VK_OEM_2, "GRAVE" => VK_OEM_3,
        "LEFTBRACKET" | "[" => VK_OEM_4, "]" => VK_OEM_6, "=" => VK_OEM_PLUS, "-" => VK_OEM_MINUS, "PGUP" => VK_PRIOR, "PGDOWN" | "PGDN" => VK_NEXT, "←" => VK_LEFT, "→" => VK_RIGHT, "↑" => VK_UP, "↓" => VK_DOWN, "BACKSLASH" => VK_OEM_5, "RIGHTBRACKET" => VK_OEM_6, "QUOTE" => VK_OEM_7,
        _ => 0,
    };
    v as u32
}

fn parse_combo(s: &str) -> (u32, u32) {
    let (mut m, mut vk) = (0u32, 0u32);
    for tok in s.split('+') {
        let t = tok.trim();
        match t.to_ascii_lowercase().as_str() {
            "alt" => m |= MOD_ALT,
            "ctrl" | "control" => m |= MOD_CONTROL,
            "shift" => m |= MOD_SHIFT,
            "win" | "super" => m |= MOD_WIN,
            "" => {}
            _ => vk = key_from_name(t),
        }
    }
    if vk == 0 { (0, 0) } else { (m, vk) }
}

// current modifier keys as MOD_* flags (async = physical state, for the low-level hook)
unsafe fn mods_now(asyn: bool) -> u32 {
    let dn = |vk: i32| -> bool {
        let st = if asyn { GetAsyncKeyState(vk) } else { GetKeyState(vk) };
        (st as u16) & 0x8000 != 0
    };
    let mut m = 0;
    if dn(VK_MENU as i32) { m |= MOD_ALT; }
    if dn(VK_CONTROL as i32) { m |= MOD_CONTROL; }
    if dn(VK_SHIFT as i32) { m |= MOD_SHIFT; }
    if dn(VK_LWIN as i32) || dn(VK_RWIN as i32) { m |= MOD_WIN; }
    m
}

// list separator is ','; a part ending with '+' means the key itself is ','
fn split_list(v: &str) -> Vec<String> {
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

unsafe fn load_config() {
    let s = g();
    // a UTF-8 BOM makes the Windows INI API ignore the first section: strip it
    {
        let path = from_w(&s.ini);
        if let Ok(b) = std::fs::read(&path) {
            if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
                let _ = std::fs::write(&path, &b[3..]);
            }
        }
    }
    let ini = s.ini.clone();
    let c = &mut s.cfg;
    let code = gp_str("general", "language", "", &ini).trim().to_ascii_lowercase();
    LANG = LANGS.iter().position(|l| l.0 == code).unwrap_or_else(|| {
        let ui = windows_sys::Win32::Globalization::GetUserDefaultUILanguage() & 0x3ff;
        LANGS.iter().position(|l| l.1 == ui).unwrap_or(0)
    });
    THEME = match gp_str("general", "theme", "system", &ini).trim().to_ascii_lowercase().as_str() {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    };
    c.gap = gp_int("general", "gap", 5, &ini).max(0);
    c.outer = gp_int("general", "outer_gap", c.gap, &ini).max(0);
    c.max_stack = gp_int("general", "max_stack", 3, &ini).clamp(1, 8) as usize;
    c.center_always = gp_int("general", "center_always", 0, &ini) != 0;
    c.next_to_active = gp_int("general", "new_window_next_to_active", 0, &ini) != 0;
    c.defw = gp_str("general", "default_width", "0.5", &ini).trim().parse().unwrap_or(0.5);
    if !(0.1..=1.0).contains(&c.defw) {
        c.defw = 0.5;
    }
    c.presets = gp_str("general", "preset_widths", "0.5, 0.67, 1", &ini)
        .split(',')
        .filter_map(|x| x.trim().parse::<f64>().ok())
        .filter(|v| (0.1..=1.0).contains(v))
        .take(8)
        .collect();
    if c.presets.is_empty() {
        c.presets.push(0.5);
    }
    c.anim = gp_int("general", "animations", 1, &ini) != 0;
    c.anim_win = c.anim && gp_int("general", "animate_windows", 1, &ini) != 0;
    c.anim_ws = c.anim && gp_int("general", "animate_workspaces", 1, &ini) != 0;
    c.anim_ov = c.anim && gp_int("general", "animate_overview", 1, &ini) != 0;
    c.ffm = gp_int("general", "focus_follows_mouse", 0, &ini) != 0;
    c.spring = gp_str("general", "animation_curve", "smooth", &ini).trim().eq_ignore_ascii_case("spring");
    c.speed = gp_str("general", "animation_speed", "20", &ini).trim().parse().unwrap_or(20.0);
    if c.speed < 1.0 {
        c.speed = 16.0;
    }
    c.ign_exe = gp_str("general", "ignore_exes", "", &ini);
    c.ign_cls = gp_str("general", "ignore_classes", "OperationStatusWindow", &ini);
    c.remember_pos = gp_int("general", "remember_minimized_position", 0, &ini) != 0;
    c.remember_width = gp_int("general", "remember_minimized_width", 1, &ini) != 0;
    load_pill_colors(c, &ini, system_light());
    c.opacity = gp_int("pill", "opacity", 100, &ini).clamp(0, 100);
    c.duration = gp_int("pill", "duration", 1500, &ini).max(200) as u32;
    c.bcol = gp_col("border", "color", "00FFB7", &ini);
    c.bwidth = gp_int("border", "width", 2, &ini).clamp(0, 8);
    c.op_act = gp_int("windows", "opacity_active", 100, &ini).clamp(0, 100);
    c.op_inact = gp_int("windows", "opacity_inactive", 100, &ini).clamp(0, 100);
    c.heights = gp_str("general", "preset_heights", "0.33, 0.5, 0.67", &ini)
        .split(',')
        .filter_map(|x| x.trim().parse::<f64>().ok())
        .filter(|v| (0.1..=1.0).contains(v))
        .take(8)
        .collect();
    if c.heights.is_empty() {
        c.heights.push(0.5);
    }
    c.edge = gp_int("general", "edge_scroll_zone", 100, &ini).clamp(2, 400);
    c.edge_speed = gp_int("general", "edge_scroll_speed", 160, &ini).clamp(1, 200) as f64;
    c.wheel = gp_int("general", "wheel_scroll", 160, &ini).clamp(10, 2000) as f64;
    c.rules = rules::load(&ini);
    s.pill_st.on = -1;
    s.binds.clear();
    for i in (0..A_COUNT).chain(A_TABS..=A_HELP).chain([A_UNDO]) {
        let v = gp_str("binds", &act_name(i), &act_def(i), &ini);
        for part in split_list(&v) {
            let (m, vk) = parse_combo(&part);
            if vk != 0 {
                s.binds.push((m, vk, i));
            }
        }
    }
    // overview keys
    s.cfg.ov_keys.clear();
    for i in (A_OVK..A_OVK + A_OVK_N).chain(A_OV_KILL..=A_OV_SEARCH) {
        let v = gp_str("overview_binds", &act_name(i), &act_def(i), &ini);
        for part in split_list(&v) {
            let (m, vk) = parse_combo(&part);
            if vk != 0 {
                s.cfg.ov_keys.push((m, vk, if i < A_OV_KILL { (i - A_OVK) as u8 } else { (i - A_OV_KILL) as u8 + OK_KILL }));
            }
        }
    }
    // mouse and wheel: fixed bindings (not configurable)
    s.cfg.mouse = vec![
        (MOD_ALT, 1, MA_MOVE),
        (MOD_ALT, 2, MA_RESIZE),
        (MOD_ALT, 4, MA_WS_WHEEL),
        (MOD_ALT | MOD_SHIFT, 4, MA_STRIP_WHEEL),
        (0, 1, MA_OV_SELECT),
        (0, 4, MA_OV_WS),
        (MOD_SHIFT, 4, MA_OV_STRIP),
        (0, 3, MA_OV_KILL),
    ];
    load_names();
}

unsafe fn unreg_hotkeys() {
    for i in 1..=300 {
        UnregisterHotKey(g().hmain, i);
    }
}

unsafe fn reg_hotkeys() -> String {
    if CAPTURING {
        return String::new();
    }
    let s = g();
    let mut fail = String::new();
    for (n, &(m, vk, a)) in s.binds.iter().enumerate() {
        if s.hk_max && !matches!(a, A_FULLSCREEN | A_FLOAT | A_CLOSE | A_MINIMIZE) {
            continue;
        }
        if RegisterHotKey(s.hmain, n as i32 + 1, m, vk) == 0 {
            log_line(&format!("hotkey not registered: {} (error {})", act_name(a), GetLastError()));
            fail.push_str(&act_name(a));
            fail.push('\n');
        }
    }
    fail
}

// ---------- tray ----------
unsafe fn nid() -> NOTIFYICONDATAW {
    let mut n: NOTIFYICONDATAW = zeroed();
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = g().hmain;
    n.uID = 1;
    n
}
unsafe fn add_tray() {
    let mut n = nid();
    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    n.uCallbackMessage = WM_TRAY;
    n.hIcon = LoadImageW(g().hinst, 1 as *const u16, IMAGE_ICON, GetSystemMetrics(SM_CXSMICON),
                         GetSystemMetrics(SM_CYSMICON), 0) as HICON;
    for (i, c) in "NiriWin".encode_utf16().enumerate() {
        n.szTip[i] = c;
    }
    Shell_NotifyIconW(NIM_ADD, &n);
}
unsafe fn del_tray() {
    Shell_NotifyIconW(NIM_DELETE, &nid());
}
unsafe fn balloon(title: &str, msg: &str) {
    let mut n = nid();
    n.uFlags = NIF_INFO;
    n.dwInfoFlags = NIIF_INFO;
    for (i, c) in title.encode_utf16().take(63).enumerate() {
        n.szInfoTitle[i] = c;
    }
    for (i, c) in msg.encode_utf16().take(255).enumerate() {
        n.szInfo[i] = c;
    }
    Shell_NotifyIconW(NIM_MODIFY, &n);
}

// ---------- model ----------
unsafe fn calc_insets(win: &mut Win) {
    let mut r: RECT = zeroed();
    let mut e: RECT = zeroed();
    GetWindowRect(win.h, &mut r);
    win.il = 0; win.it = 0; win.ir = 0; win.ib = 0;
    if DwmGetWindowAttribute(win.h, DWMWA_EXTENDED_FRAME_BOUNDS as _, &mut e as *mut RECT as *mut _, size_of::<RECT>() as u32) >= 0 {
        win.il = e.left - r.left;
        win.it = e.top - r.top;
        win.ir = r.right - e.right;
        win.ib = r.bottom - e.bottom;
    }
}

fn del_col(m: usize, k: usize, c: usize) -> Col {
    let ws = &mut g().mons[m].ws[k];
    let col = ws.cols.remove(c);
    if c < ws.fcol {
        ws.fcol -= 1;
    }
    if ws.fcol >= ws.cols.len() {
        ws.fcol = ws.cols.len().saturating_sub(1);
    }
    ws.free = false;
    col
}

fn remove_win(m: usize, k: usize, c: usize, i: usize) {
    let ws = &mut g().mons[m].ws[k];
    ws.cols[c].w.remove(i);
    if ws.cols[c].w.is_empty() {
        del_col(m, k, c);
        return;
    }
    ws.free = false;
    let col = &mut ws.cols[c];
    if col.focus > i {
        col.focus -= 1;
    }
    if col.focus >= col.w.len() {
        col.focus = col.w.len() - 1;
    }
}

unsafe fn new_win(h: HWND) -> Win {
    let mut win = Win {
        h, cx: 0.0, cy: 0.0, cw: 0.0, ch: 0.0, vx: 0.0, vy: 0.0, vw: 0.0, vh: 0.0, tx: 0.0, ty: 0.0, tw: 0.0, th: 0.0,
        il: 0, it: 0, ir: 0, ib: 0, ax: 0, ay: 0, aw: 0, ah: 0, applied: false, zm: false, sk: false, chk_t: 0,
        hf: 0.0, nob: false, fresh: false, fs: 0, minh: -1.0,
    };
    calc_insets(&mut win);
    let mut r: RECT = zeroed();
    GetWindowRect(h, &mut r);
    win.cx = (r.left + win.il) as f64;
    win.cy = (r.top + win.it) as f64;
    win.cw = (r.right - r.left - win.il - win.ir) as f64;
    win.ch = (r.bottom - r.top - win.it - win.ib) as f64;
    win.tx = win.cx; win.ty = win.cy; win.tw = win.cw; win.th = win.ch;
    win
}

unsafe fn add_win(h: HWND, m: usize, k: usize, at_end: bool, frac: f64, hf: f64, nob: bool) {
    if IsZoomed(h) != 0 {
        ShowWindow(h, SW_RESTORE);
    }
    let mut win = new_win(h);
    win.hf = hf;
    win.nob = nob;
    let s = g();
    let at_end = at_end || !s.cfg.next_to_active || k != s.mons[m].cur;
    win.fresh = k != s.mons[m].cur;
    let ws = &mut s.mons[m].ws[k];
    let pos = if at_end || ws.cols.is_empty() { ws.cols.len() } else { ws.fcol + 1 };
    ws.cols.insert(pos, Col { w: vec![win], focus: 0, frac, prevfrac: frac, tabs: false });
    if !at_end || ws.cols.len() == 1 {
        ws.fcol = pos;
    }
    ws.free = false;
}

unsafe fn add_win_restored(h: HWND, m: usize, k: usize, c: usize, frac: f64) {
    if IsZoomed(h) != 0 {
        ShowWindow(h, SW_RESTORE);
    }
    let mut win = new_win(h);
    let s = g();
    win.fresh = k != s.mons[m].cur;
    let ws = &mut s.mons[m].ws[k];
    let pos = c.min(ws.cols.len());
    ws.cols.insert(pos, Col { w: vec![win], focus: 0, frac, prevfrac: frac, tabs: false });
    if ws.cols.len() == 1 {
        ws.fcol = 0;
    } else if pos <= ws.fcol {
        ws.fcol += 1;
    }
    ws.free = false;
}

fn sync_focus(fg: HWND, allow_switch: bool) {
    if fg.is_null() {
        return;
    }
    let found = find_all(fg).or_else(|| find_all(unsafe { GetAncestor(fg, GA_ROOTOWNER) }));
    if let Some((m, k, c, i)) = found {
        let s = g();
        if k != s.mons[m].cur {
            if !allow_switch {
                return;
            }
            s.mons[m].cur = k;
        }
        s.fm = m;
        let ws = &mut s.mons[m].ws[k];
        if ws.fcol != c || ws.cols[c].focus != i {
            ws.free = false;
        }
        ws.fcol = c;
        ws.cols[c].focus = i;
    }
}

unsafe fn focus_win(h: HWND) {
    if IsIconic(h) != 0 {
        ShowWindow(h, SW_RESTORE);
    }
    if GetForegroundWindow() == h {
        return;
    }
    SetForegroundWindow(h);
    if GetForegroundWindow() != h {
        let fg = GetForegroundWindow();
        let ft = if fg.is_null() { 0 } else { GetWindowThreadProcessId(fg, null_mut()) };
        let me = GetCurrentThreadId();
        if ft != 0 && ft != me {
            AttachThreadInput(me, ft, 1);
        }
        SetForegroundWindow(h);
        if ft != 0 && ft != me {
            AttachThreadInput(me, ft, 0);
        }
    }
}

unsafe fn focus_current() {
    let s = g();
    let mon = &s.mons[s.fm];
    let ws = &mon.ws[mon.cur];
    if let Some(c) = ws.cols.get(ws.fcol) {
        focus_win(c.w[c.focus].h);
    }
}

// ---------- active window outline ----------
unsafe fn corner_radius() -> i32 {
    static mut R: i32 = -1;
    if R >= 0 {
        return R;
    }
    R = 0;
    let nt = GetModuleHandleW(w("ntdll.dll").as_ptr());
    if !nt.is_null() {
        if let Some(f) = GetProcAddress(nt, b"RtlGetVersion\0".as_ptr()) {
            let f: unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32 = std::mem::transmute(f);
            let mut vi: OSVERSIONINFOW = zeroed();
            vi.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
            if f(&mut vi) == 0 && vi.dwBuildNumber >= 22000 {
                R = (8.0 * GetDpiForSystem() as f64 / 96.0).round() as i32;
            }
        }
    }
    R
}

unsafe fn apply_border_color() {
    let s = g();
    if s.hborder.is_null() {
        return;
    }
    let c = s.cfg.bcol;
    let nb = CreateSolidBrush((c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16));
    SetClassLongPtrW(s.hborder, GCLP_HBRBACKGROUND, nb as isize);
    if !s.b_brush.is_null() {
        DeleteObject(s.b_brush);
    }
    s.b_brush = nb;
    s.b_target = null_mut();
    InvalidateRect(s.hborder, null(), 1);
}

// floating windows stay above tiled windows and the border outline
unsafe fn raise_floats() {
    let s = g();
    let fg = GetForegroundWindow();
    let fl = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    for &h in s.floats.iter() {
        if h != fg && IsWindow(h) != 0 && IsWindowVisible(h) != 0 && IsIconic(h) == 0 {
            SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, fl);
        }
    }
    if s.floats.contains(&fg) && IsIconic(fg) == 0 {
        SetWindowPos(fg, HWND_TOPMOST, 0, 0, 0, 0, fl);
    }
}

// ---------- window opacity ----------
const T_OPAC: usize = 92;

// a window we made layered: current alpha eases toward the target
struct OpEnt {
    h: HWND,
    cur: f64,
    tgt: u8,
    applied: u8,
}
static mut OP_CACHE: Vec<OpEnt> = Vec::new();
static mut OP_ACTIVE: HWND = null_mut();
static mut OP_LAST: Option<std::time::Instant> = None;
static mut OP_TIMER: bool = false;

unsafe fn op_restore(h: HWND) {
    if IsWindow(h) == 0 {
        return;
    }
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    SetWindowLongW(h, GWL_EXSTYLE, (ex & !WS_EX_LAYERED) as i32);
    SetWindowPos(h, null_mut(), 0, 0, 0, 0,
                 SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
}

pub(crate) unsafe fn opacity_reset() {
    OP_TIMER = false; // a leftover timer finds nothing to do and removes itself
    let v: Vec<OpEnt> = std::mem::take(&mut *std::ptr::addr_of_mut!(OP_CACHE));
    for e in v {
        op_restore(e.h);
    }
}

// one animation frame (~60 fps while something fades)
unsafe fn op_tick() {
    let now = std::time::Instant::now();
    let dt = OP_LAST.map(|t| now.duration_since(t).as_secs_f64()).unwrap_or(0.016).min(0.1);
    OP_LAST = Some(now);
    let animate = g().cfg.anim;
    let mut moving = false;
    for e in OP_CACHE.iter_mut() {
        let t = e.tgt as f64;
        if e.cur == t {
            continue;
        }
        e.cur = calc::fade_step(e.cur, t, dt, animate);
        if e.cur != t {
            moving = true;
        }
        let a = e.cur.round() as u8;
        if a != e.applied {
            SetLayeredWindowAttributes(e.h, 0, a, LWA_ALPHA);
            e.applied = a;
        }
    }
    if !moving {
        KillTimer(g().hmain, T_OPAC);
        OP_TIMER = false;
    }
}

unsafe fn update_opacity() {
    crumb("opacity");
    let s = g();
    let (pa, pi) = (s.cfg.op_act.clamp(0, 100), s.cfg.op_inact.clamp(0, 100));
    if !s.enabled || (pa >= 100 && pi >= 100) {
        if !OP_CACHE.is_empty() {
            opacity_reset();
        }
        return;
    }
    let fg = GetForegroundWindow();
    if !fg.is_null() {
        // a non-managed foreground window (menu, taskbar) keeps the previous active one
        if let Some((m, k, c, i)) = find_all(fg).or_else(|| find_all(GetAncestor(fg, GA_ROOTOWNER))) {
            OP_ACTIVE = s.mons[m].ws[k].cols[c].w[i].h;
        }
    }
    let mut all: Vec<HWND> = Vec::new();
    for m in s.mons.iter() {
        for ws in m.ws.iter() {
            for c in ws.cols.iter() {
                for w in c.w.iter() {
                    all.push(w.h);
                }
            }
        }
    }
    let mut i = 0;
    while i < OP_CACHE.len() {
        let h = OP_CACHE[i].h;
        if !all.contains(&h) || IsWindow(h) == 0 || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED == 0 {
            OP_CACHE.swap_remove(i);
            op_restore(h);
        } else {
            i += 1;
        }
    }
    for h in all {
        if IsWindow(h) == 0 {
            continue;
        }
        let pct = if h == OP_ACTIVE { pa } else { pi };
        // soft curve: small changes stay subtle, 0 is still fully transparent
        let tr = (100 - pct) as f64 / 100.0;
        let a = (255.0 * (1.0 - tr.powf(2.2))).round() as u8;
        match OP_CACHE.iter().position(|e| e.h == h) {
            Some(p) => OP_CACHE[p].tgt = a,
            None => {
                let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
                if a == 255 || ex & WS_EX_LAYERED != 0 {
                    continue; // nothing to do, or the app has its own transparency
                }
                SetWindowLongW(h, GWL_EXSTYLE, (ex | WS_EX_LAYERED) as i32);
                SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA);
                OP_CACHE.push(OpEnt { h, cur: 255.0, tgt: a, applied: 255 });
            }
        }
    }
    if !OP_TIMER && OP_CACHE.iter().any(|e| e.cur != e.tgt as f64) {
        OP_TIMER = true;
        OP_LAST = Some(std::time::Instant::now());
        SetTimer(s.hmain, T_OPAC, 16, None);
    }
}

// Z-order slot for the border: below every normal window, but above the desktop (Progman/WorkerW),
// so the ring is never drawn over anything and only shows in the gaps.
unsafe fn border_after() -> HWND {
    let s = g();
    let mut cur = match s.hborder.is_null() { true => null_mut(), false => GetWindow(s.hborder, GW_HWNDLAST) };
    let mut desk: HWND = null_mut();
    let mut n = 0;
    while !cur.is_null() && n < 64 {
        if cur != s.hborder {
            let mut b = [0u16; 32];
            let l = GetClassNameW(cur, b.as_mut_ptr(), 32) as usize;
            let c = String::from_utf16_lossy(&b[..l.min(32)]);
            if c == "Progman" || c == "WorkerW" {
                desk = cur;
            } else {
                break;
            }
        }
        cur = GetWindow(cur, GW_HWNDPREV);
        n += 1;
    }
    if desk.is_null() { HWND_BOTTOM } else { desk }
}

unsafe fn update_border() {
    let s = g();
    if s.hborder.is_null() {
        return;
    }
    if s.hk_off || !s.ov.is_null() {
        if !s.b_target.is_null() {
            ShowWindow(s.hborder, SW_HIDE);
            s.b_target = null_mut();
        }
        return;
    }
    let mut target: HWND = null_mut();
    let mut tmon = 0usize;
    let any = s.mons.iter().any(|m| !m.ws[m.cur].cols.is_empty());
    if s.enabled && s.cfg.bwidth > 0 && any {
        let fg = GetForegroundWindow();
        let mut gi: GUITHREADINFO = zeroed();
        gi.cbSize = size_of::<GUITHREADINFO>() as u32;
        GetGUIThreadInfo(0, &mut gi);
        let focus_root = if gi.hwndFocus.is_null() { null_mut() } else { GetAncestor(gi.hwndFocus, GA_ROOT) };
        let mut f = None;
        for cand in [fg, gi.hwndActive, focus_root] {
            if cand.is_null() {
                continue;
            }
            f = find_all(cand).or_else(|| find_all(GetAncestor(cand, GA_ROOTOWNER)));
            if f.is_some() {
                break;
            }
        }
        if f.is_none() && !fg.is_null() {
            let fmon = &s.mons[s.fm];
            let ws = &fmon.ws[fmon.cur];
            if let Some(col) = ws.cols.get(ws.fcol) {
                let t = col.w[col.focus].h;
                let (mut p1, mut p2) = (0u32, 0u32);
                GetWindowThreadProcessId(fg, &mut p1);
                GetWindowThreadProcessId(t, &mut p2);
                if p1 != 0 && p1 == p2 {
                    f = Some((s.fm, fmon.cur, ws.fcol, col.focus));
                }
            }
        }
        if let Some((m, k, c, i)) = f {
            if k == s.mons[m].cur {
                let win = s.mons[m].ws[k].cols[c].w[i];
                if !win.nob {
                    target = win.h;
                    tmon = m;
                }
                s.fm = m;
                let ws = &mut s.mons[m].ws[k];
                if ws.fcol != c || ws.cols[c].focus != i {
                    ws.fcol = c;
                    ws.cols[c].focus = i;
                    ws.free = false;
                }
            }
        }
    }
    let mut e: RECT = zeroed();
    let wa = s.mons[tmon].wa;
    if !target.is_null() {
        if IsWindow(target) == 0 || IsWindowVisible(target) == 0 || IsIconic(target) != 0 || IsZoomed(target) != 0 || cloaked(target) {
            target = null_mut();
        } else if DwmGetWindowAttribute(target, DWMWA_EXTENDED_FRAME_BOUNDS as _, &mut e as *mut RECT as *mut _, size_of::<RECT>() as u32) < 0 {
            GetWindowRect(target, &mut e);
        }
        if !target.is_null() && (e.right <= wa.left || e.left >= wa.right || e.bottom <= wa.top || e.top >= wa.bottom) {
            target = null_mut();
        }
    }
    if !target.is_null() && fullscreen(target) {
        target = null_mut();
    }
    if target.is_null() {
        if !s.b_target.is_null() {
            ShowWindow(s.hborder, SW_HIDE);
            s.b_target = null_mut();
        }
        return;
    }
    let same_rect = target == s.b_target
        && e.left == s.b_rect.left && e.top == s.b_rect.top && e.right == s.b_rect.right && e.bottom == s.b_rect.bottom
        && s.b_w == s.cfg.bwidth;
    if same_rect && IsWindowVisible(s.hborder) != 0 {
        return;
    }
    let same_size = target == s.b_target && s.b_w == s.cfg.bwidth
        && e.right - e.left == s.b_rect.right - s.b_rect.left && e.bottom - e.top == s.b_rect.bottom - s.b_rect.top;
    let bw = s.cfg.bwidth;
    let rad = corner_radius();
    let ww = e.right - e.left + 2 * bw;
    let hh = e.bottom - e.top + 2 * bw;
    SetWindowPos(s.hborder, border_after(), e.left - bw, e.top - bw, ww, hh,
                          SWP_NOACTIVATE | SWP_SHOWWINDOW | if same_rect { SWP_NOMOVE | SWP_NOSIZE } else if same_size { SWP_NOSIZE } else { 0 });
    raise_floats();
    if !same_size {
        let outer = if rad > 0 { CreateRoundRectRgn(0, 0, ww + 1, hh + 1, 2 * (rad + bw), 2 * (rad + bw)) } else { CreateRectRgn(0, 0, ww, hh) };
        let inner = if rad > 0 { CreateRoundRectRgn(bw, bw, ww - bw + 1, hh - bw + 1, 2 * rad, 2 * rad) } else { CreateRectRgn(bw, bw, ww - bw, hh - bw) };
        CombineRgn(outer, outer, inner, RGN_DIFF);
        DeleteObject(inner);
        SetWindowRgn(s.hborder, outer, 1);
    }
    s.b_target = target;
    s.b_rect = e;
    s.b_w = bw;
}

// ---------- scan ----------
struct EnumCtx {
    found: Vec<HWND>,
}
unsafe extern "system" fn enum_cb(h: HWND, l: LPARAM) -> BOOL {
    let ctx = &mut *(l as *mut EnumCtx);
    if ctx.found.len() < 64 && find_all(h).is_none() && manageable(h) {
        ctx.found.push(h);
    }
    1
}

unsafe fn scan(initial: bool) {
    if !g().enabled {
        return;
    }
    refresh_monitors();
    let mut lost = false;
    let (sm, sk) = { let s = g(); (s.fm, s.mons[s.fm].cur) };
    for m in 0..g().mons.len() {
        for k in 0..NWS {
            let mut c = g().mons[m].ws[k].cols.len();
            while c > 0 {
                c -= 1;
                if c >= g().mons[m].ws[k].cols.len() {
                    continue;
                }
                let mut i = g().mons[m].ws[k].cols[c].w.len();
                while i > 0 {
                    i -= 1;
                    let col_len = g().mons[m].ws[k].cols.get(c).map(|x| x.w.len()).unwrap_or(0);
                    if i >= col_len {
                        continue;
                    }
                    let h = g().mons[m].ws[k].cols[c].w[i].h;
                    if !alive(h) {
                        if (g().cfg.remember_pos || g().cfg.remember_width) && IsWindow(h) != 0 && IsIconic(h) != 0 {
                            let fr = g().mons[m].ws[k].cols[c].frac;
                            g().minimized.retain(|r| r.0 != h);
                            g().minimized.push((h, m, k, c, fr));
                        }
                        if m == sm && k == sk && c == g().mons[m].ws[k].fcol && i == g().mons[m].ws[k].cols[c].focus {
                            lost = true;
                        }
                        remove_win(m, k, c, i);
                    }
                }
            }
        }
    }
    g().floats.retain(|&h| IsWindow(h) != 0);
    g().minimized.retain(|r| IsWindow(r.0) != 0);
    let mut ctx = EnumCtx { found: Vec::new() };
    EnumWindows(Some(enum_cb), &mut ctx as *mut EnumCtx as LPARAM);
    for h in ctx.found {
        let rec = if g().cfg.remember_pos || g().cfg.remember_width { g().minimized.iter().position(|r| r.0 == h) } else { None };
        let defw = g().cfg.defw;
        if let Some(p) = rec {
            let (_, m, k, c, fr) = g().minimized.remove(p);
            let m = if m < g().mons.len() { m } else { 0 };
            let frac = if g().cfg.remember_width { fr } else { defw };
            if g().cfg.remember_pos {
                add_win_restored(h, m, k, c, frac);
            } else {
                let mi = g().mons[m].cur;
                add_win(h, m, mi, initial, frac, 0.0, false);
            }
        } else {
            let rule = rule_for(h).unwrap_or_default();
            let nm = g().mons.len();
            let mi = if rule.mon >= 1 && rule.mon <= nm { rule.mon - 1 } else { mon_of_win(h) };
            let k = if rule.ws > 0 { rule.ws - 1 } else { g().mons[mi].cur };
            let frac = if rule.width > 0.0 { rule.width } else { defw };
            add_win(h, mi, k, initial, frac, rule.height, rule.nob);
        }
    }
    let fg = GetForegroundWindow();
    sync_focus(fg, false);
    let s = g();
    let has = { let mon = &s.mons[s.fm]; !mon.ws[mon.cur].cols.is_empty() };
    if lost && has && is_shell_wnd(fg) {
        focus_current();
    }
    layout();
}

// ---------- actions ----------
unsafe fn switch_ws(n: usize) {
    let s = g();
    let m = s.fm;
    if n == s.mons[m].cur || n >= NWS {
        return;
    }
    s.mons[m].cur = n;
    layout();
    focus_current();
}

unsafe fn move_to_ws(n: usize) {
    let s = g();
    let m = s.fm;
    let cur = s.mons[m].cur;
    if n == cur || n >= NWS || s.mons[m].ws[cur].cols.is_empty() {
        return;
    }
    let hs = mon_hs(m);
    let fc = s.mons[m].ws[cur].fcol;
    let fi = s.mons[m].ws[cur].cols[fc].focus;
    let (frac, pf) = (s.mons[m].ws[cur].cols[fc].frac, s.mons[m].ws[cur].cols[fc].prevfrac);
    let mut win = s.mons[m].ws[cur].cols[fc].w[fi];
    remove_win(m, cur, fc, fi);
    win.cy -= (n as f64 - cur as f64) * hs;
    win.hf = 0.0;
    let t = &mut s.mons[m].ws[n];
    let pos = if t.cols.is_empty() { 0 } else { t.fcol + 1 };
    t.cols.insert(pos, Col { w: vec![win], focus: 0, frac, prevfrac: pf, tabs: false });
    t.fcol = pos;
    t.free = false;
    layout();
    focus_current();
}

unsafe fn target_hwnd() -> HWND {
    let s = g();
    let fg = GetForegroundWindow();
    if !fg.is_null() && fg != s.hmain && !is_shell_wnd(fg) {
        return fg;
    }
    let mon = &s.mons[s.fm];
    let ws = &mon.ws[mon.cur];
    ws.cols.get(ws.fcol).map(|c| c.w[c.focus].h).unwrap_or(null_mut())
}

unsafe fn mask_alt() {
    keybd_event(0xFF, 0, 0, 0);
    keybd_event(0xFF, 0, KEYEVENTF_KEYUP, 0);
}

unsafe fn set_fs(win: &mut Win, mode: u8) {
    let was = win.fs;
    win.fs = mode;
    if mode == 2 || was == 2 {
        let z = if mode == 2 { HWND_TOPMOST } else { HWND_NOTOPMOST };
        SetWindowPos(win.h, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

unsafe fn do_action(a: usize) {
    if a == A_UNDO {
        history::undo();
        return;
    }
    if (A_MV1..A_MV1 + NWS).contains(&a) || (A_WSN1..A_WSN1 + NWS).contains(&a)
        || matches!(a, A_MOVE_COL_LEFT | A_MOVE_COL_RIGHT | A_MOVE_UP | A_MOVE_DOWN | A_MOVE_FIRST | A_MOVE_LAST
            | A_EXPEL_L | A_EXPEL_R | A_CONSUME_L | A_CONSUME_R | A_MOVE_MON_L | A_MOVE_MON_R | A_WS_UP | A_WS_DOWN) {
        history::push();
    }
    if (A_MV1..A_MV1 + NWS).contains(&a) {
        move_to_ws(a - A_MV1);
        return;
    }
    if (A_WS1..A_WS1 + NWS).contains(&a) {
        switch_ws(a - A_WS1);
        return;
    }
    let s = g();
    let fm = s.fm;
    let cur = s.mons[fm].cur;
    match a {
        A_FLOAT => {
            let h = GetForegroundWindow();
            if h.is_null() {
                return;
            }
            if let Some(p) = s.floats.iter().position(|&x| x == h) {
                s.floats.remove(p);
                SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                scan(false);
            } else if let Some((m, k, c, i)) = find_all(h) {
                if k == s.mons[m].cur {
                    let mut win = s.mons[m].ws[k].cols[c].w[i];
                    if win.fs != 0 {
                        set_fs(&mut win, 0);
                    }
                    s.floats.push(h);
                    remove_win(m, k, c, i);
                    layout();
                    raise_floats();
                }
            }
            return;
        }
        A_MINIMIZE => {
            let h = target_hwnd();
            if !h.is_null() {
                ShowWindow(h, SW_MINIMIZE);
            }
            return;
        }
        A_CLOSE => {
            let h = target_hwnd();
            if !h.is_null() {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
            return;
        }
        A_FULLSCREEN => {
            let h = target_hwnd();
            if !h.is_null() {
                if IsZoomed(h) != 0 {
                    ShowWindow(h, SW_RESTORE);
                    if let Some((m, k, c, i)) = find_all(h) {
                        s.mons[m].ws[k].cols[c].w[i].applied = false;
                    }
                } else {
                    ShowWindow(h, SW_MAXIMIZE);
                }
                update_fullscreen_guard();
                layout();
            }
            return;
        }
        A_HELP => {
            extra::show_help();
            return;
        }
        A_OVERVIEW => {
            if s.ov.is_null() {
                overview_open();
            } else {
                overview_begin_close(None);
            }
            return;
        }
        A_FOCUS_MON_L | A_FOCUS_MON_R => {
            let t = if a == A_FOCUS_MON_L { fm.wrapping_sub(1) } else { fm + 1 };
            if t >= s.mons.len() {
                return;
            }
            s.fm = t;
            focus_current();
            return;
        }
        A_MOVE_MON_L | A_MOVE_MON_R => {
            let t = if a == A_MOVE_MON_L { fm.wrapping_sub(1) } else { fm + 1 };
            if t >= s.mons.len() || s.mons[fm].ws[cur].cols.is_empty() {
                return;
            }
            let f = s.mons[fm].ws[cur].fcol;
            let i = s.mons[fm].ws[cur].cols[f].focus;
            let (frac, pf) = (s.mons[fm].ws[cur].cols[f].frac, s.mons[fm].ws[cur].cols[f].prevfrac);
            let mut win = s.mons[fm].ws[cur].cols[f].w[i];
            remove_win(fm, cur, f, i);
            win.hf = 0.0;
            if win.fs != 0 {
                set_fs(&mut win, 0);
            }
            let tk = s.mons[t].cur;
            let ws = &mut s.mons[t].ws[tk];
            let pos = if ws.cols.is_empty() { 0 } else { ws.fcol + 1 };
            ws.cols.insert(pos, Col { w: vec![win], focus: 0, frac, prevfrac: pf, tabs: false });
            ws.fcol = pos;
            ws.free = false;
            s.fm = t;
            layout();
            focus_current();
            return;
        }
        A_WS_UP | A_WS_DOWN | A_WSN1..=63 => {
            let t = match a {
                A_WS_UP => cur.wrapping_sub(1),
                A_WS_DOWN => cur + 1,
                _ => a - A_WSN1,
            };
            if t >= NWS || t == cur {
                return;
            }
            let hs = mon_hs(fm);
            let mon = &mut s.mons[fm];
            let mut c0 = cur;
            while c0 != t {
                let n0 = if t > c0 { c0 + 1 } else { c0 - 1 };
                mon.ws.swap(c0, n0);
                for c in mon.ws[n0].cols.iter_mut() {
                    for win in c.w.iter_mut() {
                        win.cy -= (n0 as f64 - c0 as f64) * hs;
                    }
                }
                for c in mon.ws[c0].cols.iter_mut() {
                    for win in c.w.iter_mut() {
                        win.cy -= (c0 as f64 - n0 as f64) * hs;
                    }
                }
                c0 = n0;
            }
            mon.cur = t;
            layout();
            return;
        }
        _ => {}
    }
    if s.mons[fm].ws[cur].cols.is_empty() {
        return;
    }
    let n = s.mons[fm].ws[cur].cols.len();
    let defw = s.cfg.defw;
    let maxs = s.cfg.max_stack;
    let gap = s.cfg.gap as f64;
    let wa = s.mons[fm].wa;
    let hh = (wa.bottom - wa.top) as f64 - 2.0 * s.cfg.outer as f64;
    let presets = s.cfg.presets.clone();
    let heights = s.cfg.heights.clone();
    let mut refocus = false;
    {
        let ws = &mut s.mons[fm].ws[cur];
        if a != A_CENTER {
            ws.free = false;
        }
        match a {
            A_FOCUS_LEFT => {
                if ws.fcol > 0 {
                    ws.fcol -= 1;
                }
                refocus = true;
            }
            A_FOCUS_RIGHT => {
                if ws.fcol + 1 < n {
                    ws.fcol += 1;
                }
                refocus = true;
            }
            A_FIRST => {
                ws.fcol = 0;
                refocus = true;
            }
            A_LAST => {
                ws.fcol = n - 1;
                refocus = true;
            }
            A_TABS => {
                let col = &mut ws.cols[ws.fcol];
                col.tabs = !col.tabs;
                refocus = true;
            }
            A_FOCUS_UP | A_FOCUS_DOWN => {
                let col = &mut ws.cols[ws.fcol];
                if a == A_FOCUS_UP {
                    if col.focus > 0 {
                        col.focus -= 1;
                    }
                } else if col.focus + 1 < col.w.len() {
                    col.focus += 1;
                }
                refocus = true;
            }
            A_MOVE_UP | A_MOVE_DOWN => {
                let col = &mut ws.cols[ws.fcol];
                let i = col.focus;
                let t = if a == A_MOVE_UP { i.wrapping_sub(1) } else { i + 1 };
                if t >= col.w.len() {
                    return;
                }
                col.w.swap(i, t);
                col.focus = t;
            }
            A_MOVE_COL_LEFT | A_MOVE_COL_RIGHT => {
                let f = ws.fcol;
                let t = if a == A_MOVE_COL_LEFT { f.wrapping_sub(1) } else { f + 1 };
                if t >= n {
                    return;
                }
                ws.cols.swap(f, t);
                ws.fcol = t;
            }
            A_MOVE_FIRST => {
                let f = ws.fcol;
                let c = ws.cols.remove(f);
                ws.cols.insert(0, c);
                ws.fcol = 0;
            }
            A_MOVE_LAST => {
                let f = ws.fcol;
                let c = ws.cols.remove(f);
                ws.cols.push(c);
                ws.fcol = n - 1;
            }
            A_CYCLE_WIDTH => {
                let f = ws.fcol;
                let fr = ws.cols[f].frac;
                ws.cols[f].frac = presets.iter().copied().find(|&p| p > fr + 0.005).unwrap_or(presets[0]);
            }
            A_W_INC | A_W_DEC => {
                let f = ws.fcol;
                let d = if a == A_W_INC { 0.1 } else { -0.1 };
                ws.cols[f].frac = (ws.cols[f].frac + d).clamp(0.1, 1.0);
            }
            A_CYCLE_HEIGHT => {
                let col = &mut ws.cols[ws.fcol];
                if col.w.len() < 2 {
                    return;
                }
                let i = col.focus;
                let hf = col.w[i].hf;
                let next = heights.iter().copied().find(|&p| p > hf + 0.005).unwrap_or(heights[0]);
                for (j, wn) in col.w.iter_mut().enumerate() {
                    wn.hf = if j == i { next } else { 0.0 };
                }
            }
            A_H_INC | A_H_DEC => {
                let col = &mut ws.cols[ws.fcol];
                if col.w.len() < 2 {
                    return;
                }
                let i = col.focus;
                let eff = (col.w[i].th + gap) / (hh + gap);
                let d = if a == A_H_INC { 0.1 } else { -0.1 };
                let nv = (eff + d).clamp(0.1, 0.9);
                for (j, wn) in col.w.iter_mut().enumerate() {
                    wn.hf = if j == i { nv } else { 0.0 };
                }
            }
            A_RESET_H => {
                let f = ws.fcol;
                if ws.cols[f].w.len() > 1 {
                    let fr = ws.cols[f].frac;
                    let i = ws.cols[f].focus;
                    let mut keep = ws.cols[f].w[i];
                    keep.hf = 0.0;
                    let mut others: Vec<Win> = Vec::new();
                    for (j, wn) in ws.cols[f].w.iter().enumerate() {
                        if j != i {
                            let mut x = *wn;
                            x.hf = 0.0;
                            others.push(x);
                        }
                    }
                    ws.cols[f].w = vec![keep];
                    ws.cols[f].focus = 0;
                    for (n2, wn) in others.into_iter().enumerate() {
                        ws.cols.insert(f + 1 + n2, Col { w: vec![wn], focus: 0, frac: fr, prevfrac: fr, tabs: false });
                    }
                } else {
                    ws.cols[f].w[0].hf = 0.0;
                }
            }
            A_MAXIMIZE => {
                let col = &mut ws.cols[ws.fcol];
                if col.frac < 0.995 {
                    col.prevfrac = col.frac;
                    col.frac = 1.0;
                } else {
                    col.frac = if col.prevfrac < 0.995 { col.prevfrac } else { defw };
                }
            }
            A_CENTER => {
                ws.center = true;
            }
            A_EXPEL_L | A_EXPEL_R => {
                let left = a == A_EXPEL_L;
                let f = ws.fcol;
                if ws.cols[f].w.len() < 2 {
                    return;
                }
                let col = &mut ws.cols[f];
                let i = col.focus;
                let mut win = col.w.remove(i);
                win.hf = 0.0;
                for wn in col.w.iter_mut() {
                    wn.hf = 0.0;
                }
                if col.focus >= col.w.len() {
                    col.focus = col.w.len() - 1;
                }
                let fr = col.frac;
                let pos = if left { f } else { f + 1 };
                ws.cols.insert(pos, Col { w: vec![win], focus: 0, frac: fr, prevfrac: fr, tabs: false });
                ws.fcol = pos;
                refocus = true;
            }
            A_CONSUME_L | A_CONSUME_R => {
                // pull the neighbouring column's window into the focused column (repeat to gather up to MAX_STACK)
                let left = a == A_CONSUME_L;
                let f = ws.fcol;
                if (left && f == 0) || (!left && f + 1 >= n) {
                    return;
                }
                if ws.cols[f].w.len() >= maxs {
                    return;
                }
                let t = if left { f - 1 } else { f + 1 };
                let idx = if left { ws.cols[t].w.len() - 1 } else { 0 };
                let mut win = ws.cols[t].w.remove(idx);
                win.hf = 0.0;
                let mut f2 = f;
                if ws.cols[t].w.is_empty() {
                    ws.cols.remove(t);
                    if left {
                        f2 = f - 1;
                    }
                } else {
                    let col = &mut ws.cols[t];
                    for wn in col.w.iter_mut() {
                        wn.hf = 0.0;
                    }
                    if col.focus >= col.w.len() {
                        col.focus = col.w.len() - 1;
                    }
                }
                let col = &mut ws.cols[f2];
                for wn in col.w.iter_mut() {
                    wn.hf = 0.0;
                }
                col.w.push(win);
                ws.fcol = f2;
                refocus = true;
            }
            _ => {}
        }
    }
    layout();
    if refocus {
        focus_current();
    }
}

// ---------- mouse: configurable drag / wheel bindings ([mouse] in the ini) ----------
unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp != 0 && !CAPTURING {
        let s = g();
        let ms = &*(lp as *const MSLLHOOKSTRUCT);
        let m = wp as u32;
        let trig: u8 = match m {
            WM_LBUTTONDOWN | WM_LBUTTONUP => 1,
            WM_RBUTTONDOWN | WM_RBUTTONUP => 2,
            WM_MBUTTONDOWN | WM_MBUTTONUP => 3,
            WM_MOUSEWHEEL => 4,
            _ => 0,
        };
        if trig != 0 {
            let is_up = matches!(m, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP);
            if is_up {
                if s.drag_down && s.drag_btn == trig {
                    s.drag_down = false;
                    s.drag_btn = 0;
                    PostMessageW(s.hmain, WM_DRAG_END, 0, 0);
                    return 1;
                }
            } else if s.enabled && !s.hk_off && !s.cfg.mouse.is_empty() {
                let mods = mods_now(true);
                let act = s.cfg.mouse.iter().find(|&&(mm, tt, _)| tt == trig && mm == mods).map(|x| x.2);
                match act {
                    Some(a @ (MA_MOVE | MA_RESIZE)) if !s.drag_down => {
                        let mode: u8 = if a == MA_MOVE { 1 } else { 2 };
                        let mut h = WindowFromPoint(ms.pt);
                        if !h.is_null() {
                            h = GetAncestor(h, GA_ROOT);
                        }
                        if !h.is_null() && s.ov.is_null() {
                            let ro = GetAncestor(h, GA_ROOTOWNER);
                            if mode == 1 {
                                let f = find_all(h).or_else(|| find_all(ro));
                                if let Some((mi, k, c, i)) = f {
                                    if k == s.mons[mi].cur {
                                        let hh = s.mons[mi].ws[k].cols[c].w[i].h;
                                        s.drag_down = true;
                                        s.drag_btn = trig;
                                        s.hook_pt = ms.pt;
                                        PostMessageW(s.hmain, WM_DRAG_BEGIN, hh as WPARAM, 1);
                                        return 1;
                                    }
                                }
                            }
                            let fh = if s.floats.contains(&h) { h } else if s.floats.contains(&ro) { ro } else { null_mut() };
                            if !fh.is_null() {
                                s.drag_down = true;
                                s.drag_btn = trig;
                                s.hook_pt = ms.pt;
                                PostMessageW(s.hmain, WM_DRAG_BEGIN, fh as WPARAM, mode as LPARAM);
                                return 1;
                            }
                        }
                    }
                    Some(a @ (MA_WS_WHEEL | MA_STRIP_WHEEL)) => {
                        let delta = (ms.mouseData >> 16) as u16 as i16 as isize;
                        s.hook_pt = ms.pt;
                        PostMessageW(s.hmain, WM_WHEEL, delta as WPARAM, (a == MA_STRIP_WHEEL) as LPARAM);
                        return 1;
                    }
                    _ => {}
                }
            }
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}

unsafe fn drag_begin(h: HWND, btn: u8) {
    let s = g();
    if !s.drag_down {
        return;
    }
    let p = s.hook_pt;
    if btn == 1 {
        if let Some((m, k, c, i)) = find_all(h) {
            let off = k as f64 * mon_hs(m) - s.mons[m].cam_y;
            let win = s.mons[m].ws[k].cols[c].w[i];
            history::push();
            s.drag = Some(Drag {
                h, dx: p.x - win.cx.round() as i32, dy: p.y - (win.cy + off).round() as i32,
                kind: 0, ex: 0, ey: 0, rx: 0, ry: 0, rw: 0, rh: 0, edge_t: 0,
            });
            frames_on(F_DRAG, s.hmain, T_DRAG);
            mask_alt();
            focus_win(h);
            return;
        }
    }
    if s.floats.contains(&h) {
        let mut r: RECT = zeroed();
        GetWindowRect(h, &mut r);
        s.drag = Some(if btn == 1 {
            Drag { h, dx: p.x - r.left, dy: p.y - r.top, kind: 1, ex: 0, ey: 0, rx: 0, ry: 0, rw: 0, rh: 0, edge_t: 0 }
        } else {
            let (ww, hh) = (r.right - r.left, r.bottom - r.top);
            let ex: i8 = if p.x < r.left + ww / 3 { -1 } else if p.x > r.right - ww / 3 { 1 } else { 0 };
            let ey: i8 = if p.y < r.top + hh / 3 { -1 } else if p.y > r.bottom - hh / 3 { 1 } else { 0 };
            let (ex, ey) = if ex == 0 && ey == 0 {
                let dl = p.x - r.left;
                let dr = r.right - p.x;
                let dt = p.y - r.top;
                let db = r.bottom - p.y;
                let mn = dl.min(dr).min(dt).min(db);
                if mn == dl { (-1, 0) } else if mn == dr { (1, 0) } else if mn == dt { (0, -1) } else { (0, 1) }
            } else {
                (ex, ey)
            };
            Drag { h, dx: p.x, dy: p.y, kind: 2, ex, ey, rx: r.left, ry: r.top, rw: r.right - r.left, rh: r.bottom - r.top, edge_t: 0 }
        });
        frames_on(F_DRAG, s.hmain, T_DRAG);
        mask_alt();
        focus_win(h);
        SetWindowPos(h, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

unsafe fn drag_tick() {
    let s = g();
    let d = match s.drag { Some(d) => d, None => return };
    if IsWindow(d.h) == 0 {
        drag_end();
        return;
    }
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    if d.kind == 1 {
        SetWindowPos(d.h, null_mut(), p.x - d.dx, p.y - d.dy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        return;
    }
    if d.kind == 2 {
        let (ddx, ddy) = (p.x - d.dx, p.y - d.dy);
        let (mut l, mut t, mut r, mut b) = (d.rx, d.ry, d.rx + d.rw, d.ry + d.rh);
        if d.ex < 0 { l = (l + ddx).min(r - 160); } else if d.ex > 0 { r = (r + ddx).max(l + 160); }
        if d.ey < 0 { t = (t + ddy).min(b - 100); } else if d.ey > 0 { b = (b + ddy).max(t + 100); }
        SetWindowPos(d.h, null_mut(), l, t, r - l, b - t, SWP_NOZORDER | SWP_NOACTIVATE);
        return;
    }
    let (m, k, c, i) = match find_all(d.h) {
        Some(f) => f,
        None => {
            drag_end();
            return;
        }
    };
    let hs = mon_hs(m);
    {
        let mon = &mut s.mons[m];
        let off = k as f64 * hs - mon.cam_y;
        let ws = &mut mon.ws[k];
        ws.free = true;
        let win = &mut ws.cols[c].w[i];
        win.cx = (p.x - d.dx) as f64;
        win.tx = win.cx;
        win.cy = (p.y - d.dy) as f64 - off;
        win.ty = win.cy;
    }
    let tk_now = windows_sys::Win32::System::SystemInformation::GetTickCount64();
    static mut LAST: u64 = 0;
    let ms = tk_now.wrapping_sub(LAST).min(32) as u32;
    LAST = tk_now;
    let mut now = 0i64;
    QueryPerformanceCounter(&mut now);
    static mut QLAST: i64 = 0;
    let dt = ((now - QLAST) as f64 / s.qf as f64).clamp(0.0, 0.032);
    QLAST = now;
    let mi = mon_at(p);
    let (edge, spd) = (s.cfg.edge, s.cfg.edge_speed * dt / 0.0156);
    let wa = s.mons[mi].wa;
    let mut dv = 0.0;
    if p.x < wa.left + edge && !has_neighbor(mi, false) {
        dv = -spd;
    } else if p.x >= wa.right - edge && !has_neighbor(mi, true) {
        dv = spd;
    }
    if dv != 0.0 {
        let tk = s.mons[mi].cur;
        let ws = &mut s.mons[mi].ws[tk];
        if !ws.cols.is_empty() {
            ws.free = true;
            ws.view += dv;
        }
    }
    // top/bottom screen edge: carry the window to the neighbouring workspace
    let rc = s.mons[mi].rc;
    let dir: i32 = if p.y <= rc.top + 6 { -1 } else if p.y >= rc.bottom - 6 { 1 } else { 0 };
    let mut et = d.edge_t;
    if dir != 0 && mi == m {
        et += ms;
        if et >= 700 {
            et = 400;
            let cur = s.mons[m].cur;
            let t = cur as i32 + dir;
            if t >= 0 && (t as usize) < NWS && k == cur {
                s.fm = m;
                s.mons[m].ws[k].fcol = c;
                s.mons[m].ws[k].cols[c].focus = i;
                move_to_ws(t as usize);
            }
        }
    } else {
        et = 0;
    }
    if let Some(dd) = s.drag.as_mut() {
        dd.edge_t = et;
    }
    drag_preview(d.h);
    start_anim();
    step();
}

// where the dragged window (column c of workspace m/k) lands with the cursor at p:
// monitor, workspace, new column index, or a column to stack into and the place in it
unsafe fn drop_target(m: usize, k: usize, c: usize, p: POINT) -> (usize, usize, usize, Option<usize>, usize) {
    let s = g();
    let mi = mon_at(p);
    let tk = s.mons[mi].cur;
    let (sx, cw) = col_geom(mi, tk);
    let lx = p.x as f64 - s.mons[mi].wa.left as f64 - s.cfg.outer as f64 + s.mons[mi].ws[tk].view;
    let same = m == mi && k == tk;
    let gone = same && s.mons[m].ws[k].cols[c].w.len() == 1;
    let idx = (0..sx.len()).filter(|&j| !(gone && j == c) && sx[j] + cw[j] / 2.0 < lx).count();
    let mut stack = None;
    for j in 0..sx.len() {
        if lx >= sx[j] && lx <= sx[j] + cw[j] {
            let rel = (lx - sx[j]) / cw[j];
            if !(same && j == c) && rel >= 0.2 && rel <= 0.8 && s.mons[mi].ws[tk].cols[j].w.len() < s.cfg.max_stack {
                stack = Some(j);
            }
            break;
        }
    }
    let ypos = stack.map_or(0, |j| s.mons[mi].ws[tk].cols[j].w.iter().filter(|w| w.ty + w.th / 2.0 < p.y as f64).count());
    (mi, tk, idx, stack, ypos)
}

// while dragging, the other windows move apart to show where the window will go
unsafe fn drag_preview(h: HWND) {
    let s = g();
    let (m, k, c, _) = match find_all(h) { Some(f) => f, None => return };
    for mi in 0..s.mons.len() {
        layout_one(mi, s.mons[mi].cur);
    }
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    let (mi, tk, idx, stack, ypos) = drop_target(m, k, c, p);
    let gone = m == mi && k == tk && s.mons[m].ws[k].cols[c].w.len() == 1;
    // only a small nudge to both sides of the insertion point
    let d = 45.0 * GetDpiForSystem() as f64 / 96.0;
    let ws = &mut s.mons[mi].ws[tk];
    if let Some(j) = stack {
        for (q, win) in ws.cols[j].w.iter_mut().enumerate() {
            win.ty += if q < ypos { -d } else { d };
        }
        return;
    }
    let rest = ws.cols.iter_mut().enumerate().filter(|(j, _)| !(gone && *j == c));
    for (rank, (_, col)) in rest.enumerate() {
        for win in col.w.iter_mut().filter(|w| w.h != h) {
            win.tx += if rank < idx { -d } else { d };
        }
    }
}

unsafe fn drag_end() {
    let s = g();
    let d = match s.drag.take() { Some(d) => d, None => return };
    frames_off(F_DRAG);
    if d.kind != 0 {
        return;
    }
    let (m, k, c, i) = match find_all(d.h) {
        Some(f) => f,
        None => {
            layout();
            return;
        }
    };
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    layout_one(mon_at(p), s.mons[mon_at(p)].cur);
    let (mi, tk, idx, stack, ypos) = drop_target(m, k, c, p);
    let same = m == mi && k == tk;
    let src_len = s.mons[m].ws[k].cols[c].w.len();
    let (frac, pf) = { let col = &s.mons[m].ws[k].cols[c]; (col.frac, col.prevfrac) };
    let mut win = s.mons[m].ws[k].cols[c].w[i];
    let off_src = k as f64 * mon_hs(m) - s.mons[m].cam_y;
    let off_dst = tk as f64 * mon_hs(mi) - s.mons[mi].cam_y;
    remove_win(m, k, c, i);
    win.hf = 0.0;
    win.cy += off_src - off_dst;
    if let Some(mut j) = stack {
        if same && src_len == 1 && c < j {
            j -= 1;
        }
        let ws = &mut s.mons[mi].ws[tk];
        let col = &mut ws.cols[j];
        for wn in col.w.iter_mut() {
            wn.hf = 0.0;
        }
        let pos = ypos.min(col.w.len());
        col.w.insert(pos, win);
        col.focus = pos;
        ws.fcol = j;
        ws.free = false;
        s.fm = mi;
        layout();
        focus_win(d.h);
        return;
    }
    let ws = &mut s.mons[mi].ws[tk];
    let idx = idx.min(ws.cols.len());
    ws.cols.insert(idx, Col { w: vec![win], focus: 0, frac, prevfrac: pf, tabs: false });
    ws.fcol = idx;
    ws.free = false;
    s.fm = mi;
    layout();
    focus_win(d.h);
}

// ---------- reload / exit ----------
unsafe fn reload_config(notify: bool) {
    unreg_hotkeys();
    load_config();
    let fail = if g().enabled && !g().hk_off { reg_hotkeys() } else { String::new() };
    apply_border_color();
    g().pill_st.on = -1;
    for mon in g().mons.iter_mut() {
        for ws in mon.ws.iter_mut() {
            for c in ws.cols.iter_mut() {
                for win in c.w.iter_mut() {
                    win.applied = false;
                }
            }
        }
    }
    layout();
    if !fail.is_empty() {
        balloon("NiriWin", &format!("{}\n{}", t("Failed to register hotkeys:", "Не удалось зарегистрировать сочетания клавиш:"), fail));
    } else if notify {
        balloon("NiriWin", t("Config reloaded", "Конфигурация перезагружена"));
    }
}

unsafe fn restore_all() {
    let s = g();
    let mut n = 0;
    for mon in s.mons.iter() {
        let wa = mon.wa;
        for ws in mon.ws.iter() {
            for c in ws.cols.iter() {
                for win in c.w.iter() {
                    if IsWindow(win.h) == 0 {
                        continue;
                    }
                    let mut r: RECT = zeroed();
                    GetWindowRect(win.h, &mut r);
                    if r.right <= wa.left || r.left >= wa.right || r.top >= wa.bottom || r.bottom <= wa.top {
                        SetWindowPos(win.h, null_mut(), wa.left + 40 + n * 30, wa.top + 40 + n * 30, 0, 0,
                                     SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                        n += 1;
                    }
                }
            }
        }
    }
}

unsafe fn load_pill_colors(c: &mut Cfg, ini: &[u16], light: bool) {
    let (ps, d) = if light {
        ("pill_light", ["FFFFFF", "000000", "000000", "000000", "000000", "000000", "FFFFFF"])
    } else {
        ("pill", ["202020", "484848", "FFFFFF", "FFFFFF", "808080", "808080", "202020"])
    };
    c.bg = gp_col(ps, "background", d[0], ini);
    c.border = gp_col(ps, "border", d[1], ini);
    c.text = gp_col(ps, "text", d[2], ini);
    c.accent = gp_col(ps, "accent", d[3], ini);
    c.dots = gp_col(ps, "dots", d[4], ini);
    c.divider = gp_col(ps, "divider", d[5], ini);
    c.badge = gp_col(ps, "badge_text", d[6], ini);
}

unsafe fn system_light() -> bool {
    match THEME {
        1 => return true,
        2 => return false,
        _ => {}
    }
    os_light()
}
unsafe fn os_light() -> bool {
    let mut k: HKEY = null_mut();
    let mut r = false;
    if RegOpenKeyExW(HKEY_CURRENT_USER, w("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(), 0, KEY_READ, &mut k) == 0 {
        let (mut v, mut n) = (0u32, 4u32);
        if RegQueryValueExW(k, w("AppsUseLightTheme").as_ptr(), null(), null_mut(), &mut v as *mut u32 as *mut u8, &mut n) == 0 {
            r = v != 0;
        }
        RegCloseKey(k);
    }
    r
}

// ---------- autostart / menu ----------
const RUNKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

unsafe fn autostart_on() -> bool {
    let mut k: HKEY = null_mut();
    let mut r = false;
    if RegOpenKeyExW(HKEY_CURRENT_USER, w(RUNKEY).as_ptr(), 0, KEY_READ, &mut k) == 0 {
        r = RegQueryValueExW(k, w("NiriWin").as_ptr(), null(), null_mut(), null_mut(), null_mut()) == 0;
        RegCloseKey(k);
    }
    r
}

unsafe fn set_autostart(on: bool) {
    let mut k: HKEY = null_mut();
    if RegOpenKeyExW(HKEY_CURRENT_USER, w(RUNKEY).as_ptr(), 0, KEY_SET_VALUE, &mut k) != 0 {
        return;
    }
    if on {
        let mut exe = [0u16; 520];
        GetModuleFileNameW(null_mut(), exe.as_mut_ptr(), 520);
        let v = w(&format!("\"{}\"", from_w(&exe)));
        RegSetValueExW(k, w("NiriWin").as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32);
    } else {
        RegDeleteValueW(k, w("NiriWin").as_ptr());
    }
    RegCloseKey(k);
}

unsafe fn set_enabled(on: bool) {
    let s = g();
    if on == s.enabled {
        return;
    }
    s.enabled = on;
    if !on {
        unreg_hotkeys();
        KillTimer(s.hmain, T_ANIM);
        frames_off(F_WIN);
        s.anim_on = false;
        refresh_monitors();
        restore_all();
        for mon in s.mons.iter_mut() {
            for ws in mon.ws.iter_mut() {
                *ws = Ws::default();
            }
            mon.cur = 0;
            mon.cam_y = 0.0;
            mon.cam_t = 0.0;
        }
        s.fm = 0;
        s.drag = None;
        frames_off(F_DRAG);
        s.hk_off = false;
        hide_pill();
        update_border();
    } else {
        if !s.hk_off {
            reg_hotkeys();
        }
        scan(true);
    }
}

unsafe fn update_fullscreen_guard() {
    let s = g();
    if !s.enabled {
        return;
    }
    let fg = GetForegroundWindow();
    let mut off = false;
    let mut mx = false;
    if !fg.is_null() && fg != s.hmain && fg != s.ov && !is_shell_wnd(fg) {
        off = fullscreen(fg) && !find_all(fg).map(|(m, k, c, i)| s.mons[m].ws[k].cols[c].w[i].fs != 0).unwrap_or(false);
        mx = !off && IsZoomed(fg) != 0;
    }
    if off != s.hk_off || mx != s.hk_max {
        s.hk_off = off;
        s.hk_max = mx;
        unreg_hotkeys();
        if !off {
            reg_hotkeys();
        }
    }
}

unsafe fn enable_menu_theme() {
    // uxtheme ordinals: 135 = SetPreferredAppMode (2 = ForceDark, 3 = ForceLight), 136 = FlushMenuThemes
    let ux = LoadLibraryW(w("uxtheme.dll").as_ptr());
    if ux.is_null() {
        return;
    }
    if let Some(f) = GetProcAddress(ux, 135usize as *const u8) {
        let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
        f(if system_light() { 3 } else { 2 });
    }
    if let Some(f) = GetProcAddress(ux, 136usize as *const u8) {
        let f: unsafe extern "system" fn() = std::mem::transmute(f);
        f();
    }
}

unsafe fn show_menu() {
    let m = CreatePopupMenu();
    let s = g();
    let add = |flags: u32, id: usize, text: &str| {
        AppendMenuW(m, flags, id, w(text).as_ptr());
    };
    enable_menu_theme();
    add(MF_STRING, M_SETTINGS, t("Settings", "Настройки"));
    add(MF_STRING, M_APPLY_RULES, t("Apply rules", "Применить правила"));
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    add(MF_STRING | if s.enabled { 0 } else { MF_CHECKED }, M_TOGGLE, t("Disable", "Отключить"));
    add(MF_STRING | if autostart_on() { MF_CHECKED } else { 0 }, M_AUTOSTART, t("Run at startup", "Запускать при входе в Windows"));
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    add(MF_STRING, M_EXIT, t("Exit", "Выход"));
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    SetForegroundWindow(s.hmain);
    TrackPopupMenu(m, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, 0, s.hmain, null());
    PostMessageW(s.hmain, WM_NULL, 0, 0);
    DestroyMenu(m);
}

unsafe extern "system" fn wndproc(hw: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m != 0 && m == g().tb_created {
        add_tray();
        return 0;
    }
    match m {
        WM_COMMAND => {
            match wp & 0xFFFF {
                M_TOGGLE => set_enabled(!g().enabled),
                M_RELOAD => reload_config(true),
                M_SETTINGS => settings::open(),
                M_APPLY_RULES => {
                    let n = rules::apply_now();
                    balloon("NiriWin", &format!("{}: {n}", t("Rules applied to windows", "Правила применены к окнам")));
                }
                M_AUTOSTART => set_autostart(!autostart_on()),
                M_EXIT => {
                    DestroyWindow(hw);
                }
                _ => {}
            }
            0
        }
        WM_TRAY => {
            let ev = (lp & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP || ev == WM_RBUTTONUP {
                show_menu();
            }
            0
        }
        WM_QUERYENDSESSION => {
            history::freeze(true);
            1
        }
        WM_ENDSESSION if wp == 0 => {
            history::freeze(false);
            0
        }
        update::WM_UPDATE => {
            update::report(lp != 0);
            0
        }
        WM_HOTKEY => {
            if wp >= 1 && wp <= g().binds.len() {
                do_action(g().binds[wp - 1].2);
                show_pill();
            }
            0
        }
        WM_SCAN_REQ => {
            SetTimer(hw, T_SCAN, 60, None);
            0
        }
        WM_FG_EVT => {
            update_fullscreen_guard();
            if g().enabled {
                sync_focus(wp as HWND, true);
                layout();
            }
            update_border();
            0
        }
        WM_DRAG_BEGIN => {
            drag_begin(wp as HWND, lp as u8);
            0
        }
        WM_DRAG_END => {
            drag_end();
            0
        }
        WM_WHEEL => {
            let s = g();
            if s.enabled {
                let mi = mon_at(s.hook_pt);
                if lp == 1 {
                    let step = s.cfg.wheel * (wp as isize as f64) / 120.0;
                    let mon = &mut s.mons[mi];
                    let k = mon.cur;
                    let ws = &mut mon.ws[k];
                    if !ws.cols.is_empty() {
                        ws.free = true;
                        ws.view -= step;
                        layout();
                    }
                } else {
                    let cur = s.mons[mi].cur;
                    let t = if (wp as isize) > 0 { cur.wrapping_sub(1) } else { cur + 1 };
                    if t < NWS {
                        s.fm = mi;
                        switch_ws(t);
                        show_pill();
                    }
                }
                mask_alt();
            }
            0
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            if g().enabled {
                layout();
            }
            0
        }
        WM_TIMER => {
            match wp {
                T_ANIM => {
                    frame_done(F_WIN);
                    if g().anim_on {
                        step();
                    }
                }
                T_FADE => fade_tick(),
                T_SCAN => {
                    KillTimer(hw, T_SCAN);
                    scan(false);
                }
                T_POLL => {
                    scan(false);
                    history::save();
                }
                T_PILL => hide_pill(),
                T_DRAG => {
                    frame_done(F_DRAG);
                    drag_tick();
                }
                T_FFM => extra::ffm_tick(),
                T_OPAC => op_tick(),
                T_BORDER => {
                    update_border();
                    update_opacity();
                    update_fullscreen_guard();
                }
                _ => {}
            }
            0
        }
        WM_DESTROY => {
            let s = g();
            for &hk in &s.hooks {
                UnhookWinEvent(hk);
            }
            unreg_hotkeys();
            KillTimer(hw, T_ANIM);
            KillTimer(hw, T_POLL);
            UnhookWindowsHookEx(s.hmouse);
            frames_off(F_DRAG);
            refresh_monitors();
            opacity_reset();
            restore_all();
            del_tray();
            DestroyWindow(s.hpill);
            DestroyWindow(s.hborder);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hw, m, wp, lp),
    }
}

unsafe extern "system" fn win_evt(_hk: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _t: u32, _ms: u32) {
    if h.is_null() {
        return;
    }
    let hm = g().hmain;
    if ev == EVENT_SYSTEM_FOREGROUND {
        PostMessageW(hm, WM_FG_EVT, h as WPARAM, 0);
        return;
    }
    if obj != OBJID_WINDOW || child != CHILDID_SELF as i32 {
        return;
    }
    if GetAncestor(h, GA_PARENT) != GetDesktopWindow() {
        return;
    }
    PostMessageW(hm, WM_SCAN_REQ, 0, 0);
}

unsafe fn make_class(hi: HINSTANCE, name: &str, proc_: WNDPROC, brush: HBRUSH, cursor: bool) {
    let n = w(name);
    let mut wc: WNDCLASSW = zeroed();
    wc.lpfnWndProc = proc_;
    wc.hInstance = hi;
    wc.lpszClassName = n.as_ptr();
    wc.hbrBackground = brush;
    if cursor {
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    }
    RegisterClassW(&wc);
}

fn main() {
    std::panic::set_hook(Box::new(|p| {
        log_line(&format!("crash: {p}"));
        unsafe { recover::rescue(); }
    }));
    unsafe {
        // Without this Windows scales our coordinates on screens above 100% while DWM keeps
        // returning physical pixels: windows and the border end up in the wrong place.
        // Must run before any window or monitor call (the watchdog needs it too).
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let a: Vec<String> = std::env::args().collect();
        if a.len() == 3 && a[1] == "--guard" {
            recover::guard(a[2].parse().unwrap_or(0));
            return;
        }
        let hi = GetModuleHandleW(null());
        let mtx = CreateMutexW(null(), 1, w("NiriWin_SingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        recover::install();
        recover::rescue(); // windows left off-screen by a previous crash
        recover::spawn_guard();
        let mut exe = [0u16; 520];
        GetModuleFileNameW(null_mut(), exe.as_mut_ptr(), 520);
        let mut path = from_w(&exe);
        if let Some(p) = path.rfind('\\') {
            path.truncate(p + 1);
        }
        path.push_str("NiriWin.ini");
        let mut qf = 0i64;
        QueryPerformanceFrequency(&mut qf);
        timeBeginPeriod(1);
        let rgb0 = Rgb::default();
        G = Some(State {
            mons: Vec::new(), fm: 0, floats: Vec::new(), minimized: Vec::new(), enabled: true,
            cfg: Cfg {
                gap: 4, outer: 4, center_always: false, next_to_active: false, max_stack: 3, defw: 0.5, presets: vec![0.5], anim: true, anim_win: true, anim_ws: true, anim_ov: true, spring: false, ffm: false, ws_names: Vec::new(), speed: 20.0,
                ign_exe: String::new(), ign_cls: String::new(), remember_pos: true, remember_width: true, bcol: rgb0, bwidth: 1, op_act: 100, op_inact: 100, bg: rgb0, border: rgb0,
                text: rgb0, accent: rgb0, dots: rgb0, divider: rgb0, badge: rgb0, opacity: 95, duration: 1500,
                heights: vec![0.5], rules: Vec::new(), edge: 24, edge_speed: 20.0, wheel: 160.0, ov_keys: Vec::new(), mouse: Vec::new(),
            },
            binds: Vec::new(),
            hmain: null_mut(), hpill: null_mut(), hborder: null_mut(), hinst: hi, ini: w(&path),
            qf, qlast: 0, anim_on: false, pill_visible: false,
            pill_st: PillSt { on: -1, mon: 0, ws: 0, cnt: 0, act: 0, pct: 0, hpct: 0, wa: 0 },
            b_target: null_mut(), b_rect: zeroed(), b_w: 0, b_brush: null_mut(),
            hk_off: false, hk_max: false,
            tb_created: RegisterWindowMessageW(w("TaskbarCreated").as_ptr()), hooks: Vec::new(),
            hmouse: null_mut(), drag: None, drag_down: false, hook_pt: zeroed(),
            drag_btn: 0, ov: null_mut(), ov_thumbs: Vec::new(), ov_items: Vec::new(), ov_rows: Vec::new(),
        });
        refresh_monitors();
        enable_menu_theme();
        make_class(hi, "NiriWinPopup", Some(wndproc), (COLOR_BTNFACE + 1) as HBRUSH, true);
        let hm = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w("NiriWinPopup").as_ptr(), w("NiriWin").as_ptr(),
                                 WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), hi, null());
        g().hmain = hm;
        make_class(hi, "NiriWinPill", Some(DefWindowProcW), null_mut(), false);
        g().hpill = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            w("NiriWinPill").as_ptr(), w("").as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null());
        make_class(hi, "NiriWinBorder", Some(DefWindowProcW), GetStockObject(WHITE_BRUSH) as HBRUSH, false);
        g().hborder = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            w("NiriWinBorder").as_ptr(), w("").as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null());
        SetLayeredWindowAttributes(g().hborder, 0, 255, LWA_ALPHA);
        add_tray();
        load_config();
        apply_border_color();
        let fail = reg_hotkeys();
        if !fail.is_empty() {
            balloon("NiriWin", &format!("{}\n{}", t("Failed to register hotkeys:", "Не удалось зарегистрировать сочетания клавиш:"), fail));
        }
        if settings::first_run() {
            settings::open();
        }
        for ev in [EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE, EVENT_OBJECT_DESTROY, 0x8018, EVENT_SYSTEM_FOREGROUND,
                   EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND] {
            let hk = SetWinEventHook(ev, ev, null_mut(), Some(win_evt), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            g().hooks.push(hk);
        }
        g().hmouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hi, 0);
        scan(true);
        history::load();
        if gp_int("general", "auto_update", 1, &g().ini) != 0 {
            update::check(false);
        }
        SetTimer(hm, T_POLL, 1000, None);
        SetTimer(hm, T_BORDER, 40, None);
        SetTimer(hm, T_FFM, 60, None);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        CloseHandle(mtx);
    }
}
