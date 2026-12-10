// NiriWin - scrollable tiling window manager for Windows (Niri-style), Rust port.
#![windows_subsystem = "windows"]
#![allow(static_mut_refs, non_snake_case, clippy::missing_safety_doc)]

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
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
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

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
const T_ANIM: usize = 1;
const T_SCAN: usize = 2;
const T_POLL: usize = 3;
const T_PILL: usize = 4;
const T_BORDER: usize = 5;
const T_DRAG: usize = 6;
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
    tx: f64, ty: f64, tw: f64, th: f64,
    il: i32, it: i32, ir: i32, ib: i32,
    ax: i32, ay: i32, aw: i32, ah: i32,
    applied: bool,
    hf: f64,
    nob: bool,
    fresh: bool,
    fs: u8,
    minh: f64,
}

#[derive(Clone)]
struct Col {
    w: Vec<Win>,
    focus: usize,
    frac: f64,
    prevfrac: f64,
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
    rc: RECT,
    wa: RECT,
    ws: Vec<Ws>,
    cur: usize,
    cam_y: f64,
    cam_t: f64,
}

#[derive(Clone, Default)]
struct Rule {
    exe: String,
    ws: usize,
    mon: usize,
    width: f64,
    height: f64,
    nob: bool,
}

struct Cfg {
    gap: i32,
    outer: i32,
    center_always: bool,
    max_stack: usize,
    defw: f64,
    presets: Vec<f64>,
    anim: bool,
    speed: f64,
    ign_exe: String,
    ign_cls: String,
    remember_pos: bool,
    remember_width: bool,
    bcol: Rgb,
    bwidth: i32,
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
        _ => "height_decrease".into(),
    }
}
fn act_def(i: usize) -> String {
    match i {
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
    let gap = s.cfg.gap as f64;
    let wa = s.mons[m].wa;
    let avail = (wa.right - wa.left) as f64 - 2.0 * s.cfg.outer as f64;
    let (mut sx, mut cw, mut pos) = (Vec::new(), Vec::new(), 0.0);
    for col in s.mons[m].ws[k].cols.iter() {
        let wd = (col.frac * (avail + gap) - gap).max(120.0);
        sx.push(pos);
        cw.push(wd);
        pos += wd + gap;
    }
    (sx, cw)
}
fn new_mon(hmon: HMONITOR, rc: RECT, wa: RECT) -> Mon {
    Mon { hmon, rc, wa, ws: (0..NWS).map(|_| Ws::default()).collect(), cur: 0, cam_y: 0.0, cam_t: 0.0 }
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
    let e = exe_name(h);
    s.cfg.rules.iter().find(|r| r.exe.eq_ignore_ascii_case(&e)).cloned()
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

// ---------- config ----------
unsafe fn gp_str(sec: &str, key: &str, def: &str, ini: &[u16]) -> String {
    let mut b = [0u16; 512];
    GetPrivateProfileStringW(w(sec).as_ptr(), w(key).as_ptr(), w(def).as_ptr(), b.as_mut_ptr(), 512, ini.as_ptr());
    from_w(&b)
}
unsafe fn gp_int(sec: &str, key: &str, def: i32, ini: &[u16]) -> i32 {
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

unsafe fn parse_rules(ini: &[u16]) -> Vec<Rule> {
    let mut buf = vec![0u16; 16384];
    let n = GetPrivateProfileSectionW(w("rules").as_ptr(), buf.as_mut_ptr(), buf.len() as u32, ini.as_ptr()) as usize;
    let mut out = Vec::new();
    let mut start = 0;
    for i in 0..=n.min(buf.len() - 1) {
        if buf[i] != 0 {
            continue;
        }
        if i > start {
            let line = String::from_utf16_lossy(&buf[start..i]);
            let line = line.trim();
            if !line.starts_with(';') && !line.starts_with('#') {
                if let Some((k, v)) = line.split_once('=') {
                    let mut r = Rule { exe: k.trim().to_string(), ..Default::default() };
                    for t in v.split(',') {
                        let t = t.trim().to_ascii_lowercase();
                        if let Ok(n) = t.parse::<usize>() {
                            if (1..=NWS).contains(&n) {
                                r.ws = n;
                            }
                        } else if let Some(x) = t.strip_prefix("monitor:") {
                            r.mon = x.trim().parse().unwrap_or(0);
                        } else if let Some(x) = t.strip_prefix("height:") {
                            let p: f64 = x.trim().trim_end_matches('%').trim().parse().unwrap_or(0.0) / 100.0;
                            if (0.1..=1.0).contains(&p) {
                                r.height = p;
                            }
                        } else if t == "no_border" {
                            r.nob = true;
                        } else if let Some(x) = t.strip_suffix('%') {
                            let p: f64 = x.trim().parse().unwrap_or(0.0) / 100.0;
                            if (0.1..=1.0).contains(&p) {
                                r.width = p;
                            }
                        }
                    }
                    if !r.exe.is_empty() {
                        out.push(r);
                    }
                }
            }
        }
        start = i + 1;
    }
    out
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
    c.gap = gp_int("general", "gap", 4, &ini).max(0);
    c.outer = gp_int("general", "outer_gap", c.gap, &ini).max(0);
    c.max_stack = gp_int("general", "max_stack", 3, &ini).clamp(1, 8) as usize;
    c.center_always = gp_int("general", "center_always", 0, &ini) != 0;
    c.defw = gp_str("general", "default_width", "0.5", &ini).trim().parse().unwrap_or(0.5);
    if !(0.1..=1.0).contains(&c.defw) {
        c.defw = 0.5;
    }
    c.presets = gp_str("general", "preset_widths", "0.333,0.5,0.667", &ini)
        .split(',')
        .filter_map(|x| x.trim().parse::<f64>().ok())
        .filter(|v| (0.1..=1.0).contains(v))
        .take(8)
        .collect();
    if c.presets.is_empty() {
        c.presets.push(0.5);
    }
    c.anim = gp_int("general", "animations", 1, &ini) != 0;
    c.speed = gp_str("general", "animation_speed", "16", &ini).trim().parse().unwrap_or(16.0);
    if c.speed < 1.0 {
        c.speed = 16.0;
    }
    c.ign_exe = gp_str("general", "ignore_exes", "", &ini);
    c.ign_cls = gp_str("general", "ignore_classes", "", &ini);
    c.remember_pos = gp_int("general", "remember_minimized_position", 1, &ini) != 0;
    c.remember_width = gp_int("general", "remember_minimized_width", 1, &ini) != 0;
    load_pill_colors(c, &ini, system_light());
    c.opacity = gp_int("pill", "opacity", 95, &ini).clamp(10, 100);
    c.duration = gp_int("pill", "duration", 1500, &ini).max(200) as u32;
    c.bcol = gp_col("border", "color", "FFFFFF", &ini);
    c.bwidth = gp_int("border", "width", 1, &ini).clamp(0, 8);
    c.heights = gp_str("general", "preset_heights", "0.333,0.5,0.667,1", &ini)
        .split(',')
        .filter_map(|x| x.trim().parse::<f64>().ok())
        .filter(|v| (0.1..=1.0).contains(v))
        .take(8)
        .collect();
    if c.heights.is_empty() {
        c.heights.push(0.5);
    }
    c.edge = gp_int("general", "edge_scroll_zone", 24, &ini).clamp(2, 400);
    c.edge_speed = gp_int("general", "edge_scroll_speed", 20, &ini).clamp(1, 200) as f64;
    c.wheel = gp_int("general", "wheel_scroll", 160, &ini).clamp(10, 2000) as f64;
    c.rules = parse_rules(&ini);
    s.pill_st.on = -1;
    s.binds.clear();
    for i in 0..A_COUNT {
        let v = gp_str("binds", &act_name(i), &act_def(i), &ini);
        // list separator is ','; a part ending with '+' means the key itself is ','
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
        for part in combos {
            let (m, vk) = parse_combo(&part);
            if vk != 0 {
                s.binds.push((m, vk, i));
            }
        }
    }
}

unsafe fn unreg_hotkeys() {
    for i in 1..=300 {
        UnregisterHotKey(g().hmain, i);
    }
}

unsafe fn reg_hotkeys() -> String {
    let s = g();
    let mut fail = String::new();
    for (n, &(m, vk, a)) in s.binds.iter().enumerate() {
        if s.hk_max && !matches!(a, A_FULLSCREEN | A_FLOAT | A_CLOSE | A_MINIMIZE) {
            continue;
        }
        if RegisterHotKey(s.hmain, n as i32 + 1, m, vk) == 0 {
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
        h, cx: 0.0, cy: 0.0, cw: 0.0, ch: 0.0, tx: 0.0, ty: 0.0, tw: 0.0, th: 0.0,
        il: 0, it: 0, ir: 0, ib: 0, ax: 0, ay: 0, aw: 0, ah: 0, applied: false,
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
    let at_end = at_end || k != s.mons[m].cur;
    win.fresh = k != s.mons[m].cur;
    let ws = &mut s.mons[m].ws[k];
    let pos = if at_end || ws.cols.is_empty() { ws.cols.len() } else { ws.fcol + 1 };
    ws.cols.insert(pos, Col { w: vec![win], focus: 0, frac, prevfrac: frac });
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
    ws.cols.insert(pos, Col { w: vec![win], focus: 0, frac, prevfrac: frac });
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

// ---------- animation ----------
fn ease(c: &mut f64, t: f64, a: f64, moving: &mut bool) {
    *c += (t - *c) * a;
    if (t - *c).abs() < 0.5 {
        *c = t;
    } else {
        *moving = true;
    }
}

unsafe fn step() {
    let s = g();
    let mut now = 0i64;
    QueryPerformanceCounter(&mut now);
    let mut dt = (now - s.qlast) as f64 / s.qf as f64;
    s.qlast = now;
    dt = dt.clamp(0.001, 0.05);
    let a = if s.cfg.anim { 1.0 - (-dt * s.cfg.speed).exp() } else { 1.0 };
    let total: usize = s.mons.iter().map(|m| m.ws.iter().map(|w| w.cols.iter().map(|c| c.w.len()).sum::<usize>()).sum::<usize>()).sum();
    let mut moving = false;
    let mut dp = if total > 0 { BeginDeferWindowPos(total as i32) } else { null_mut() };
    let park_y = GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN) + 100;
    let rcs: Vec<RECT> = s.mons.iter().map(|m| m.rc).collect();
    let drag_h = match s.drag { Some(d) => d.h, None => null_mut() };
    let ov_on = !s.ov.is_null();
    for mi in 0..s.mons.len() {
        let mon = &mut s.mons[mi];
        let wa = mon.wa;
        let hs = (wa.bottom - wa.top) as f64;
        let mut cam = mon.cam_y;
        let camt = mon.cam_t;
        let mrc = mon.rc;
        ease(&mut cam, camt, a, &mut moving);
        mon.cam_y = cam;
        for k in 0..NWS {
            let off = k as f64 * hs - cam;
            for col in mon.ws[k].cols.iter_mut() {
                for win in col.w.iter_mut() {
                    let (ttx, tty, ttw, tth) = match win.fs {
                        1 => (wa.left as f64, wa.top as f64, (wa.right - wa.left) as f64, (wa.bottom - wa.top) as f64),
                        2 => (mrc.left as f64, mrc.top as f64, (mrc.right - mrc.left) as f64, (mrc.bottom - mrc.top) as f64),
                        _ => (win.tx, win.ty, win.tw, win.th),
                    };
                    ease(&mut win.cx, ttx, a, &mut moving);
                    ease(&mut win.cy, tty, a, &mut moving);
                    ease(&mut win.cw, ttw, a, &mut moving);
                    ease(&mut win.ch, tth, a, &mut moving);
                    if IsZoomed(win.h) != 0 {
                        win.applied = false;
                        continue;
                    }
                    if IsIconic(win.h) != 0 || (win.fs == 0 && fullscreen(win.h)) {
                        continue;
                    }
                    let vx = win.cx.round() as i32;
                    let vy = (win.cy + off).round() as i32;
                    let vw = win.cw.round() as i32;
                    let vh = win.ch.round() as i32;
                    let ox = vx - win.il;
                    let mut oy = vy - win.it;
                    let ow = vw + win.il + win.ir;
                    let oh = vh + win.it + win.ib;
                    if win.h != drag_h {
                        let outside = vx + vw <= wa.left || vx >= wa.right || vy + vh <= wa.top || vy >= wa.bottom;
                        let hit_other = rcs.iter().enumerate().any(|(j, r)| {
                            j != mi && vx < r.right && vx + vw > r.left && vy < r.bottom && vy + vh > r.top
                        });
                        if outside || hit_other || ov_on {
                            oy = park_y;
                        }
                    }
                    if win.applied && ox == win.ax && oy == win.ay && ow == win.aw && oh == win.ah {
                        continue;
                    }
                    let mut fl = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
                    if win.applied && ow == win.aw && oh == win.ah {
                        fl |= SWP_NOSIZE;
                    }
                    if !dp.is_null() {
                        let n = DeferWindowPos(dp, win.h, null_mut(), ox, oy, ow, oh, fl);
                        if !n.is_null() {
                            dp = n;
                        } else {
                            dp = null_mut();
                            SetWindowPos(win.h, null_mut(), ox, oy, ow, oh, fl | SWP_ASYNCWINDOWPOS);
                        }
                    } else {
                        SetWindowPos(win.h, null_mut(), ox, oy, ow, oh, fl | SWP_ASYNCWINDOWPOS);
                    }
                    win.ax = ox; win.ay = oy; win.aw = ow; win.ah = oh; win.applied = true;
                }
            }
        }
    }
    if !dp.is_null() {
        EndDeferWindowPos(dp);
    }
    if !moving && s.anim_on {
        KillTimer(s.hmain, T_ANIM);
        s.anim_on = false;
    }
    update_border();
}

unsafe fn start_anim() {
    let s = g();
    if !s.cfg.anim {
        step();
        return;
    }
    if !s.anim_on {
        s.anim_on = true;
        QueryPerformanceCounter(&mut s.qlast);
        SetTimer(s.hmain, T_ANIM, 8, None);
    }
}

// ---------- status pill ----------
fn blend(im: &mut [u8], iw: i32, ih: i32, cx: f64, cy: f64, hx: f64, hy: f64, r: f64, c: Rgb, alpha: f64) {
    let x0 = ((cx - hx - 1.0).floor() as i32).max(0);
    let x1 = ((cx + hx + 1.0).ceil() as i32).min(iw - 1);
    let y0 = ((cy - hy - 1.0).floor() as i32).max(0);
    let y1 = ((cy + hy + 1.0).ceil() as i32).min(ih - 1);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let qx = (x as f64 + 0.5 - cx).abs() - (hx - r);
            let qy = (y as f64 + 0.5 - cy).abs() - (hy - r);
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
            let a = (0.5 - d).min(1.0) * alpha;
            if a <= 0.0 {
                continue;
            }
            let i = ((y * iw + x) * 4) as usize;
            im[i] = (im[i] as f64 + (c.b as f64 - im[i] as f64) * a) as u8;
            im[i + 1] = (im[i + 1] as f64 + (c.g as f64 - im[i + 1] as f64) * a) as u8;
            im[i + 2] = (im[i + 2] as f64 + (c.r as f64 - im[i + 2] as f64) * a) as u8;
        }
    }
}

unsafe fn draw_pill(wsn: usize, cnt: i32, act: i32, pct: i32, hpct: i32) {
    let s = g();
    let cfg = &s.cfg;
    let sc = GetDpiForSystem() as f64 / 96.0;
    let hh = (40.0 * sc).round() as i32;
    let pad = 8.0 * sc;
    let badge_d = hh as f64 - 2.0 * pad;
    let gap = 12.0 * sc;
    let rpad = 18.0 * sc;
    let dot_d = 6.0 * sc;
    let act_w = 16.0 * sc;
    let sp = 5.0 * sc;
    let s0 = w(&format!("{}", wsn));
    let s1 = w(&if cnt > 0 { format!("{}/{}", act, cnt) } else { "0".to_string() });
    let s2 = w(&if pct > 0 { format!("W {}%  H {}%", pct, hpct) } else { "\u{2014}".to_string() });
    let n = cnt.min(8);
    let ad = (if cnt > 0 { act - 1 } else { -1 }).min(n - 1);

    let sdc = GetDC(null_mut());
    let dc = CreateCompatibleDC(sdc);
    let mut lf: LOGFONTW = zeroed();
    lf.lfQuality = ANTIALIASED_QUALITY as u8;
    // Windows 11 system font; falls back to Segoe UI where it is not installed
    let mut face = "Segoe UI";
    for cand in ["Segoe UI Variable Text", "Segoe UI Variable Display"] {
        let mut t: LOGFONTW = zeroed();
        for (i, c) in cand.encode_utf16().enumerate() {
            t.lfFaceName[i] = c;
        }
        t.lfHeight = -14;
        let hf = CreateFontIndirectW(&t);
        let o = SelectObject(dc, hf);
        let mut got = [0u16; 64];
        GetTextFaceW(dc, 64, got.as_mut_ptr());
        SelectObject(dc, o);
        DeleteObject(hf);
        if from_w(&got).eq_ignore_ascii_case(cand) {
            face = cand;
            break;
        }
    }
    for (i, c) in face.encode_utf16().enumerate() {
        lf.lfFaceName[i] = c;
    }
    lf.lfHeight = -((14.0 * sc).round() as i32);
    lf.lfWeight = FW_SEMIBOLD as i32;
    let f1 = CreateFontIndirectW(&lf);
    lf.lfHeight = -((13.0 * sc).round() as i32);
    lf.lfWeight = FW_BOLD as i32;
    let fb = CreateFontIndirectW(&lf);
    let (mut z0, mut z1, mut z2): (SIZE, SIZE, SIZE) = (zeroed(), zeroed(), zeroed());
    SelectObject(dc, fb);
    GetTextExtentPoint32W(dc, s0.as_ptr(), s0.len() as i32 - 1, &mut z0);
    SelectObject(dc, f1);
    GetTextExtentPoint32W(dc, s1.as_ptr(), s1.len() as i32 - 1, &mut z1);
    GetTextExtentPoint32W(dc, s2.as_ptr(), s2.len() as i32 - 1, &mut z2);

    let dots_w = if n > 0 { (n - 1) as f64 * (dot_d + sp) + act_w } else { 0.0 };
    let x_badge = pad;
    let x_dots = x_badge + badge_d + gap;
    let x_t1 = x_dots + if n > 0 { dots_w + gap } else { 0.0 };
    let x_div = x_t1 + z1.cx as f64 + gap;
    let x_t2 = x_div + sc + gap;
    let ww = (x_t2 + z2.cx as f64 + rpad).ceil() as i32;

    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = ww;
    bi.bmiHeader.biHeight = -hh;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    let mut bits: *mut core::ffi::c_void = null_mut();
    let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let old = SelectObject(dc, bmp);
    let im = std::slice::from_raw_parts_mut(bits as *mut u8, (ww * hh * 4) as usize);
    for px in im.chunks_exact_mut(4) {
        px[0] = cfg.bg.b as u8; px[1] = cfg.bg.g as u8; px[2] = cfg.bg.r as u8; px[3] = 255;
    }
    let cy = hh as f64 / 2.0;
    blend(im, ww, hh, x_badge + badge_d / 2.0, cy, badge_d / 2.0, badge_d / 2.0, badge_d / 2.0, cfg.accent, 1.0);
    let mut x = x_dots;
    for i in 0..n {
        let wd = if i == ad { act_w } else { dot_d };
        let col = if i == ad { cfg.accent } else { cfg.dots };
        blend(im, ww, hh, x + wd / 2.0, cy, wd / 2.0, dot_d / 2.0, dot_d / 2.0, col, 1.0);
        x += wd + sp;
    }
    blend(im, ww, hh, x_div + 0.5 * sc, cy, 0.5 * sc, 8.0 * sc, 0.5 * sc, cfg.divider, 1.0);

    SetBkMode(dc, TRANSPARENT as i32);
    SetTextAlign(dc, TA_LEFT | TA_TOP);
    let mut tm: TEXTMETRICW = zeroed();
    SelectObject(dc, fb);
    GetTextMetricsW(dc, &mut tm);
    let rgb = |c: Rgb| (c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16);
    SetTextColor(dc, rgb(cfg.badge));
    TextOutW(dc, (x_badge + (badge_d - z0.cx as f64) / 2.0).round() as i32, (hh - tm.tmHeight) / 2, s0.as_ptr(), s0.len() as i32 - 1);
    SelectObject(dc, f1);
    GetTextMetricsW(dc, &mut tm);
    SetTextColor(dc, rgb(cfg.text));
    TextOutW(dc, x_t1.round() as i32, (hh - tm.tmHeight) / 2, s1.as_ptr(), s1.len() as i32 - 1);
    SetTextColor(dc, rgb(cfg.accent));
    TextOutW(dc, x_t2.round() as i32, (hh - tm.tmHeight) / 2, s2.as_ptr(), s2.len() as i32 - 1);
    GdiFlush();

    let opa = cfg.opacity as f64 / 100.0;
    for y in 0..hh {
        for xx in 0..ww {
            let qx = (xx as f64 + 0.5 - ww as f64 / 2.0).abs() - (ww as f64 / 2.0 - hh as f64 / 2.0);
            let my = (y as f64 + 0.5 - hh as f64 / 2.0).abs();
            let d = (qx.max(0.0).powi(2) + my * my).sqrt() - hh as f64 / 2.0;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            let b = (d + 1.5).clamp(0.0, 1.0) * 0.9;
            let i = ((y * ww + xx) * 4) as usize;
            let mix = |p: u8, t: i32| (p as f64 + (t as f64 - p as f64) * b) as u8;
            let (pb, pg, pr) = (mix(im[i], cfg.border.b), mix(im[i + 1], cfg.border.g), mix(im[i + 2], cfg.border.r));
            let a = (255.0 * opa * cov) as u32;
            im[i] = (pb as u32 * a / 255) as u8;
            im[i + 1] = (pg as u32 * a / 255) as u8;
            im[i + 2] = (pr as u32 * a / 255) as u8;
            im[i + 3] = a as u8;
        }
    }
    let wa = s.mons[s.fm].wa;
    let pd = POINT { x: wa.left + (wa.right - wa.left - ww) / 2, y: wa.bottom - hh - (12.0 * sc).round() as i32 };
    let ps = POINT { x: 0, y: 0 };
    let sz = SIZE { cx: ww, cy: hh };
    let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    UpdateLayeredWindow(s.hpill, sdc, &pd, &sz, dc, &ps, 0, &bf, ULW_ALPHA);
    SetWindowPos(s.hpill, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteObject(f1);
    DeleteObject(fb);
    DeleteDC(dc);
    ReleaseDC(null_mut(), sdc);
}

unsafe fn update_pill() {
    let s = g();
    if s.hpill.is_null() || !s.pill_visible {
        return;
    }
    static mut LAST_THEME_CHECK: u64 = 0;
    static mut LAST_LIGHT: Option<bool> = None;
    let tk = windows_sys::Win32::System::SystemInformation::GetTickCount64();
    if tk.wrapping_sub(LAST_THEME_CHECK) > 1500 {
        LAST_THEME_CHECK = tk;
        let l = system_light();
        if LAST_LIGHT.is_some() && LAST_LIGHT != Some(l) {
            let ini = s.ini.clone();
            load_pill_colors(&mut s.cfg, &ini, l);
            s.pill_st.on = -1;
        }
        LAST_LIGHT = Some(l);
    }
    let fg = GetForegroundWindow();
    let fs = !fg.is_null() && fg != s.hpill && fg != s.hmain && !is_shell_wnd(fg) && fullscreen(fg);
    let on = s.enabled && !fs;
    let (fm, cur, mwa) = (s.fm, s.mons[s.fm].cur, s.mons[s.fm].wa);
    let (mut cnt, mut act, mut pct, mut hpct) = (0i32, 0i32, 0i32, 0i32);
    {
        let ws = &s.mons[fm].ws[cur];
        if !ws.cols.is_empty() {
            for (c, col) in ws.cols.iter().enumerate() {
                if c < ws.fcol {
                    act += col.w.len() as i32;
                }
                cnt += col.w.len() as i32;
            }
            act += ws.cols[ws.fcol].focus as i32 + 1;
            pct = (ws.cols[ws.fcol].frac * 100.0).round() as i32;
            let col = &ws.cols[ws.fcol];
            let hh = (mwa.bottom - mwa.top) as f64 - 2.0 * s.cfg.outer as f64;
            let gp = s.cfg.gap as f64;
            let th = if col.w.is_empty() { 0.0 } else { col.w[col.focus.min(col.w.len() - 1)].th };
            hpct = if th > 0.0 { (((th + gp) / (hh + gp)) * 100.0).round().clamp(1.0, 100.0) as i32 } else { 100 };
        }
    }
    let wa = mwa.left + mwa.right * 31 + mwa.bottom * 131;
    let st = PillSt { on: on as i32, mon: fm, ws: cur, cnt, act, pct, hpct, wa };
    if st == s.pill_st {
        return;
    }
    s.pill_st = st;
    if !on {
        ShowWindow(s.hpill, SW_HIDE);
        return;
    }
    draw_pill(cur + 1, cnt, act, pct, hpct);
}

unsafe fn show_pill() {
    let s = g();
    if s.hpill.is_null() || !s.enabled {
        return;
    }
    s.pill_visible = true;
    s.pill_st.on = -1;
    update_pill();
    SetTimer(s.hmain, T_PILL, s.cfg.duration, None);
}
unsafe fn hide_pill() {
    let s = g();
    KillTimer(s.hmain, T_PILL);
    s.pill_visible = false;
    s.pill_st.on = -1;
    if !s.hpill.is_null() {
        ShowWindow(s.hpill, SW_HIDE);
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
    let bw = s.cfg.bwidth;
    let rad = corner_radius();
    let ww = e.right - e.left + 2 * bw;
    let hh = e.bottom - e.top + 2 * bw;
    SetWindowPos(s.hborder, s.hpill, e.left - bw, e.top - bw, ww, hh,
                          SWP_NOACTIVATE | SWP_SHOWWINDOW | if same_rect { SWP_NOMOVE | SWP_NOSIZE } else { 0 });
    raise_floats();
    if !same_rect {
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

// ---------- layout ----------
unsafe fn query_min_h(h: HWND) -> f64 {
    let mut mmi: MINMAXINFO = zeroed();
    let mut res: usize = 0;
    let ok = SendMessageTimeoutW(h, WM_GETMINMAXINFO, 0, &mut mmi as *mut _ as LPARAM, SMTO_ABORTIFHUNG, 40, &mut res);
    if ok == 0 { 0.0 } else { mmi.ptMinTrackSize.y as f64 }
}

fn layout_one(mi: usize, k: usize) {
    let s = g();
    let gap = s.cfg.gap as f64;
    let outer = s.cfg.outer as f64;
    let calways = s.cfg.center_always;
    let drag_h = match s.drag { Some(d) => d.h, None => null_mut() };
    let mon = &mut s.mons[mi];
    let wa = mon.wa;
    let ws = &mut mon.ws[k];
    if ws.cols.is_empty() {
        return;
    }
    if ws.fcol >= ws.cols.len() {
        ws.fcol = ws.cols.len() - 1;
    }
    let avail = (wa.right - wa.left) as f64 - 2.0 * outer;
    let hh = (wa.bottom - wa.top) as f64 - 2.0 * outer;
    let mut cw = Vec::new();
    let mut sx = Vec::new();
    let mut pos = 0.0;
    for col in ws.cols.iter_mut() {
        let wd = (col.frac * (avail + gap) - gap).max(120.0);
        cw.push(wd);
        sx.push(pos);
        pos += wd + gap;
        if col.focus >= col.w.len() {
            col.focus = col.w.len() - 1;
        }
    }
    let total = pos - gap;
    let f = ws.fcol;
    if calways && !ws.free {
        ws.center = true;
    }
    if ws.center {
        ws.view = sx[f] + cw[f] / 2.0 - avail / 2.0;
        ws.free = true;
        ws.center = false;
    } else if !ws.free {
        if cw[f] >= avail || sx[f] < ws.view {
            ws.view = sx[f];
        } else if sx[f] + cw[f] > ws.view + avail {
            ws.view = sx[f] + cw[f] - avail;
        }
    }
    if ws.free {
        let last = ws.cols.len() - 1;
        let lo = ((cw[0] - avail) / 2.0).min(0.0);
        let hi = (total - avail).max(sx[last] + (cw[last] - avail) / 2.0).max(lo);
        ws.view = ws.view.clamp(lo, hi);
    } else {
        if total <= avail {
            ws.view = 0.0;
        } else if ws.view > total - avail {
            ws.view = total - avail;
        }
        if ws.view < 0.0 {
            ws.view = 0.0;
        }
    }
    let view = ws.view;
    for (c, col) in ws.cols.iter_mut().enumerate() {
        let n = col.w.len();
        let tot = hh - (n as f64 - 1.0) * gap;
        let mut hs = vec![0.0f64; n];
        if n == 1 {
            hs[0] = hh;
        } else {
            let (mut fixed, mut autos) = (0.0, 0usize);
            for (i, wn) in col.w.iter().enumerate() {
                if wn.hf > 0.0 {
                    hs[i] = (wn.hf * (hh + gap) - gap).max(80.0);
                    fixed += hs[i];
                } else {
                    autos += 1;
                }
            }
            if autos > 0 {
                let each = ((tot - fixed) / autos as f64).max(80.0);
                for (i, wn) in col.w.iter().enumerate() {
                    if wn.hf <= 0.0 {
                        hs[i] = each;
                    }
                }
            }
            let sum: f64 = hs.iter().sum();
            if (autos == 0 && (sum - tot).abs() > 1.0) || sum > tot + 0.5 {
                for v in hs.iter_mut() {
                    *v *= tot / sum;
                }
            }
        }
        if n > 1 {
            // respect each window's own minimum height, shrink the others so gaps stay intact
            let mut mins = vec![0.0f64; n];
            for (i, wn) in col.w.iter_mut().enumerate() {
                if wn.minh < 0.0 {
                    wn.minh = (unsafe { query_min_h(wn.h) } - (wn.it + wn.ib) as f64).max(0.0);
                }
                mins[i] = wn.minh;
                if hs[i] < mins[i] {
                    hs[i] = mins[i];
                }
            }
            let sum: f64 = hs.iter().sum();
            if sum > tot + 0.5 {
                let spare: f64 = (0..n).map(|i| (hs[i] - mins[i]).max(0.0)).sum();
                if spare > 0.0 {
                    let f = ((sum - tot) / spare).min(1.0);
                    for i in 0..n {
                        hs[i] -= (hs[i] - mins[i]).max(0.0) * f;
                    }
                }
            }
        }
        let mut y = wa.top as f64 + outer;
        for (i, win) in col.w.iter_mut().enumerate() {
            let h = hs[i];
            if win.h != drag_h {
                win.tx = wa.left as f64 + outer + sx[c] - view;
                win.ty = y;
                win.tw = cw[c];
                win.th = h;
                if win.fresh {
                    win.cx = win.tx; win.cy = win.ty; win.cw = win.tw; win.ch = win.th;
                    win.fresh = false;
                }
            }
            y += h + gap;
        }
    }
}

unsafe fn layout() {
    refresh_monitors();
    let nm = g().mons.len();
    for m in 0..nm {
        for k in 0..NWS {
            layout_one(m, k);
        }
        let mon = &mut g().mons[m];
        mon.cam_t = mon.cur as f64 * (mon.wa.bottom - mon.wa.top) as f64;
    }
    start_anim();
    update_pill();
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
    t.cols.insert(pos, Col { w: vec![win], focus: 0, frac, prevfrac: pf });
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
            ws.cols.insert(pos, Col { w: vec![win], focus: 0, frac, prevfrac: pf });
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
                        ws.cols.insert(f + 1 + n2, Col { w: vec![wn], focus: 0, frac: fr, prevfrac: fr });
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
                ws.cols.insert(pos, Col { w: vec![win], focus: 0, frac: fr, prevfrac: fr });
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

// ---------- mouse: Alt+drag / Alt+wheel ----------
unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp != 0 {
        let s = g();
        let ms = &*(lp as *const MSLLHOOKSTRUCT);
        let alt = (GetAsyncKeyState(VK_MENU as i32) as u16) & 0x8000 != 0;
        let m = wp as u32;
        if (m == WM_LBUTTONDOWN || m == WM_RBUTTONDOWN) && alt && s.enabled && !s.hk_off && !s.drag_down {
            let btn: u8 = if m == WM_LBUTTONDOWN { 1 } else { 2 };
            let mut h = WindowFromPoint(ms.pt);
            if !h.is_null() {
                h = GetAncestor(h, GA_ROOT);
            }
            if !h.is_null() && s.ov.is_null() {
                let ro = GetAncestor(h, GA_ROOTOWNER);
                if btn == 1 {
                    let f = find_all(h).or_else(|| find_all(ro));
                    if let Some((mi, k, c, i)) = f {
                        if k == s.mons[mi].cur {
                            let hh = s.mons[mi].ws[k].cols[c].w[i].h;
                            s.drag_down = true;
                            s.drag_btn = 1;
                            s.hook_pt = ms.pt;
                            PostMessageW(s.hmain, WM_DRAG_BEGIN, hh as WPARAM, 1);
                            return 1;
                        }
                    }
                }
                let fh = if s.floats.contains(&h) { h } else if s.floats.contains(&ro) { ro } else { null_mut() };
                if !fh.is_null() {
                    s.drag_down = true;
                    s.drag_btn = btn;
                    s.hook_pt = ms.pt;
                    PostMessageW(s.hmain, WM_DRAG_BEGIN, fh as WPARAM, btn as LPARAM);
                    return 1;
                }
            }
        } else if s.drag_down && ((m == WM_LBUTTONUP && s.drag_btn == 1) || (m == WM_RBUTTONUP && s.drag_btn == 2)) {
            s.drag_down = false;
            s.drag_btn = 0;
            PostMessageW(s.hmain, WM_DRAG_END, 0, 0);
            return 1;
        } else if m == WM_MOUSEWHEEL && alt && s.enabled && !s.hk_off {
            let delta = (ms.mouseData >> 16) as u16 as i16 as isize;
            let shift = (GetAsyncKeyState(VK_SHIFT as i32) as u16) & 0x8000 != 0;
            s.hook_pt = ms.pt;
            PostMessageW(s.hmain, WM_WHEEL, delta as WPARAM, shift as LPARAM);
            return 1;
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
            s.drag = Some(Drag {
                h, dx: p.x - win.cx.round() as i32, dy: p.y - (win.cy + off).round() as i32,
                kind: 0, ex: 0, ey: 0, rx: 0, ry: 0, rw: 0, rh: 0, edge_t: 0,
            });
            SetTimer(s.hmain, T_DRAG, 10, None);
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
        SetTimer(s.hmain, T_DRAG, 10, None);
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
    let mi = mon_at(p);
    let (edge, spd) = (s.cfg.edge, s.cfg.edge_speed);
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
        layout();
    }
    // top/bottom screen edge: carry the window to the neighbouring workspace
    let rc = s.mons[mi].rc;
    let dir: i32 = if p.y <= rc.top + 6 { -1 } else if p.y >= rc.bottom - 6 { 1 } else { 0 };
    let mut et = d.edge_t;
    if dir != 0 && mi == m {
        et += 1;
        if et >= 45 {
            et = 25;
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
    step();
}

unsafe fn drag_end() {
    let s = g();
    let d = match s.drag.take() { Some(d) => d, None => return };
    KillTimer(s.hmain, T_DRAG);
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
    let mi = mon_at(p);
    let tk = s.mons[mi].cur;
    let outer = s.cfg.outer as f64;
    let (sx, cw) = col_geom(mi, tk);
    let lx = p.x as f64 - s.mons[mi].wa.left as f64 - outer + s.mons[mi].ws[tk].view;
    let same = m == mi && k == tk;
    let idx = (0..sx.len()).filter(|&j| !(same && j == c) && sx[j] + cw[j] / 2.0 < lx).count();
    let mut stack: Option<usize> = None;
    for j in 0..sx.len() {
        if lx >= sx[j] && lx <= sx[j] + cw[j] {
            let rel = (lx - sx[j]) / cw[j];
            if !(same && j == c) && rel >= 0.2 && rel <= 0.8 && s.mons[mi].ws[tk].cols[j].w.len() < s.cfg.max_stack {
                stack = Some(j);
            }
            break;
        }
    }
    let ypos = {
        let mut n = 0usize;
        if let Some(j) = stack {
            for wn in s.mons[mi].ws[tk].cols[j].w.iter() {
                if wn.ty + wn.th / 2.0 < p.y as f64 {
                    n += 1;
                }
            }
        }
        n
    };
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
    ws.cols.insert(idx, Col { w: vec![win], focus: 0, frac, prevfrac: pf });
    ws.fcol = idx;
    ws.free = false;
    s.fm = mi;
    layout();
    focus_win(d.h);
}

// ---------- overview ----------
static mut OV_REG: bool = false;
static mut OV_PALE: HWND = null_mut();
static mut OV_PALE_IDX: usize = usize::MAX;
static mut OV_PALE_REG: bool = false;
// color-key: pixels of this color are fully transparent (wallpaper shows through)
const OV_KEY: u32 = 0x00010001;
const OV_TIMER: usize = 77;
const OV_GAP: f64 = 10.0; // gap between workspaces
const OV_ZOOM: f64 = 0.5; // Niri overview zoom

// window rects relative to the workspace-area center, unscaled: (dx0, dy0, dx1, dy1, row index)
static mut OV_W: Vec<(f64, f64, f64, f64, usize)> = Vec::new();
static mut OV_NROWS: usize = 0;
static mut OV_GEOM: (f64, f64, f64, f64) = (0.0, 0.0, 0.0, 0.0); // center x/y (client coords), wa width/height
static mut OV_ORG: (i32, i32) = (0, 0);
static mut OV_Z: f64 = 1.0;
static mut OV_ZT: f64 = 0.5;
static mut OV_POS: f64 = 0.0; // current row position (float, rows)
static mut OV_POST: f64 = 0.0;
static mut OV_X: f64 = 0.0; // horizontal scroll (unscaled units), only for rows wider than the screen
static mut OV_XT: f64 = 0.0;
static mut OV_XMIN: f64 = 0.0;
static mut OV_XMAX: f64 = 0.0;
static mut OV_WIDE: Vec<bool> = Vec::new();
static mut OV_CATCH: HWND = null_mut();
static mut OV_SEL: (usize, usize, usize) = (0, usize::MAX, 0); // (row, column, window); column MAX = empty workspace
static mut OV_IDX: Vec<(usize, usize, usize)> = Vec::new(); // parallel to ov_items
static mut OV_PALE_VIS: bool = false;
static mut OV_CATCH_REG: bool = false;
static mut OV_LAST: i64 = 0;
static mut OV_CLOSING: bool = false;
// what to do when the closing animation ends: (monitor, workspace, window or null)
static mut OV_PENDING: Option<(usize, usize, HWND)> = None;

unsafe fn ov_cursor_click() {
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    overview_click(p.x - OV_ORG.0, p.y - OV_ORG.1);
}

// wheel: vertical = switch workspaces, with Shift = horizontal scroll
unsafe fn ov_wheel(wp: WPARAM) {
    if OV_CLOSING || g().ov.is_null() {
        return;
    }
    let d = ((wp >> 16) & 0xffff) as u16 as i16 as f64 / 120.0;
    let n = if d >= 0.0 { d.floor().max(1.0) } else { d.ceil().min(-1.0) };
    if (wp & 0x4) != 0 {
        ov_hscroll(-n);
    } else {
        ov_vscroll(-n);
    }
}

unsafe fn ov_row_sel(ri: usize) -> (usize, usize, usize) {
    let s = g();
    let (_, m, k) = s.ov_rows[ri];
    let ws = &s.mons[m].ws[k];
    if ws.cols.is_empty() {
        (ri, usize::MAX, 0)
    } else {
        let c = ws.fcol.min(ws.cols.len() - 1);
        (ri, c, ws.cols[c].focus.min(ws.cols[c].w.len() - 1))
    }
}

// move the selection; the view follows it smoothly
unsafe fn ov_select(sel: (usize, usize, usize)) {
    OV_SEL = sel;
    OV_POST = sel.0 as f64;
    if sel.1 != usize::MAX && OV_WIDE.get(sel.0).copied().unwrap_or(false) {
        if let Some(i) = OV_IDX.iter().position(|&x| x == sel) {
            let (x0, _, x1, _, _) = OV_W[i];
            OV_XT = ((x0 + x1) / 2.0).clamp(OV_XMIN, OV_XMAX);
        }
    }
    ov_kick();
}

unsafe fn ov_move_row(dir: i32) {
    let n = g().ov_rows.len() as i32;
    let t = OV_SEL.0 as i32 + dir;
    if t >= 0 && t < n {
        ov_select(ov_row_sel(t as usize));
    }
}

unsafe fn ov_vscroll(rows: f64) {
    if OV_CLOSING {
        return;
    }
    let dir = if rows < 0.0 { -1 } else { 1 };
    for _ in 0..(rows.abs().round() as i32) {
        ov_move_row(dir);
    }
}

unsafe fn ov_move_h(dir: i32) {
    if OV_CLOSING {
        return;
    }
    let (ri, c, _) = OV_SEL;
    if c == usize::MAX {
        return;
    }
    let s = g();
    let (_, m, k) = s.ov_rows[ri];
    let cols = &s.mons[m].ws[k].cols;
    let nc = (c as i32 + dir).clamp(0, cols.len() as i32 - 1) as usize;
    if nc != c {
        ov_select((ri, nc, cols[nc].focus.min(cols[nc].w.len() - 1)));
    }
}

unsafe fn ov_move_v(dir: i32) {
    if OV_CLOSING {
        return;
    }
    let (ri, c, i) = OV_SEL;
    if c != usize::MAX {
        let s = g();
        let (_, m, k) = s.ov_rows[ri];
        let n = s.mons[m].ws[k].cols[c].w.len() as i32;
        let ni = i as i32 + dir;
        if ni >= 0 && ni < n {
            ov_select((ri, c, ni as usize));
            return;
        }
    }
    ov_move_row(dir);
}

unsafe fn ov_hscroll(steps: f64) {
    let dir = if steps < 0.0 { -1 } else { 1 };
    for _ in 0..(steps.abs().round() as i32) {
        ov_move_h(dir);
    }
}

// handles wheel/click for the helper windows (pale area and the invisible catcher)
unsafe extern "system" fn pale_proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            ov_cursor_click();
            0
        }
        WM_MOUSEWHEEL => {
            ov_wheel(wp);
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}

// recompute all rects from zoom/position, update thumbnails, pale window and repaint
unsafe fn ov_apply() {
    let s = g();
    if s.ov.is_null() {
        return;
    }
    let (wcx, wcy, waw, wah) = OV_GEOM;
    let z = OV_Z;
    let step = wah * z + OV_GAP;
    for i in 0..s.ov_rows.len() {
        let cy = wcy + (i as f64 - OV_POS) * step;
        s.ov_rows[i].0 = RECT {
            left: (wcx - waw * z / 2.0).round() as i32,
            top: (cy - wah * z / 2.0).round() as i32,
            right: (wcx + waw * z / 2.0).round() as i32,
            bottom: (cy + wah * z / 2.0).round() as i32,
        };
    }
    for (i, &(x0, y0, x1, y1, ri)) in OV_W.iter().enumerate() {
        let cy = wcy + (ri as f64 - OV_POS) * step;
        let xs = if OV_WIDE.get(ri).copied().unwrap_or(false) { -OV_X } else { 0.0 };
        let r = RECT {
            left: (wcx + (x0 + xs) * z).round() as i32,
            top: (cy + y0 * z).round() as i32,
            right: (wcx + (x1 + xs) * z).round() as i32,
            bottom: (cy + y1 * z).round() as i32,
        };
        s.ov_items[i].0 = r;
        let th = s.ov_thumbs[i];
        if th != 0 {
            let mut pr: DWM_THUMBNAIL_PROPERTIES = zeroed();
            pr.dwFlags = DWM_TNP_RECTDESTINATION;
            pr.rcDestination = r;
            DwmUpdateThumbnailProperties(th, &pr);
        }
    }
    if !OV_PALE.is_null() {
        let want = OV_SEL.1 == usize::MAX;
        if want != OV_PALE_VIS {
            OV_PALE_VIS = want;
            ShowWindow(OV_PALE, if want { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        OV_PALE_IDX = if want { OV_SEL.0 } else { usize::MAX };
    }
    if !OV_PALE.is_null() && OV_PALE_IDX < s.ov_rows.len() {
        let r = s.ov_rows[OV_PALE_IDX].0;
        SetWindowPos(OV_PALE, null_mut(), OV_ORG.0 + r.left, OV_ORG.1 + r.top, r.right - r.left, r.bottom - r.top,
                     SWP_NOZORDER | SWP_NOACTIVATE);
    }
    InvalidateRect(s.ov, null(), 0);
}

unsafe fn ov_kick() {
    let s = g();
    if !s.ov.is_null() {
        QueryPerformanceCounter(&mut OV_LAST);
        SetTimer(s.ov, OV_TIMER, 8, None);
    }
}

unsafe fn ov_tick() {
    let s = g();
    if s.ov.is_null() {
        return;
    }
    let mut now = 0i64;
    QueryPerformanceCounter(&mut now);
    let dt = ((now - OV_LAST) as f64 / s.qf as f64).clamp(0.0005, 0.05);
    OV_LAST = now;
    let a = if s.cfg.anim { 1.0 - (-dt * s.cfg.speed).exp() } else { 1.0 };
    let mut moving = false;
    OV_Z += (OV_ZT - OV_Z) * a;
    if (OV_ZT - OV_Z).abs() < 0.002 { OV_Z = OV_ZT; } else { moving = true; }
    OV_POS += (OV_POST - OV_POS) * a;
    if (OV_POST - OV_POS).abs() < 0.002 { OV_POS = OV_POST; } else { moving = true; }
    OV_X += (OV_XT - OV_X) * a;
    if (OV_XT - OV_X).abs() < 0.5 { OV_X = OV_XT; } else { moving = true; }
    ov_apply();
    if !moving {
        KillTimer(s.ov, OV_TIMER);
        if OV_CLOSING {
            ov_finish();
        }
    }
}

unsafe fn overview_close() {
    let s = g();
    OV_CLOSING = false;
    OV_W.clear();
    OV_IDX.clear();
    OV_PALE_VIS = false;
    for t in s.ov_thumbs.drain(..) {
        if t != 0 {
            DwmUnregisterThumbnail(t);
        }
    }
    s.ov_items.clear();
    s.ov_rows.clear();
    if !s.ov.is_null() {
        let h = s.ov;
        s.ov = null_mut();
        KillTimer(h, OV_TIMER);
        if !OV_PALE.is_null() {
            DestroyWindow(OV_PALE);
            OV_PALE = null_mut();
        }
        if !OV_CATCH.is_null() {
            DestroyWindow(OV_CATCH);
            OV_CATCH = null_mut();
        }
        DestroyWindow(h);
        for mon in s.mons.iter_mut() {
            for ws in mon.ws.iter_mut() {
                for c in ws.cols.iter_mut() {
                    for win in c.w.iter_mut() {
                        win.applied = false;
                    }
                }
            }
        }
        layout();
    }
}

// zoom back in (animated) and then apply `pending`
unsafe fn overview_begin_close(pending: Option<(usize, usize, HWND)>) {
    let s = g();
    if s.ov.is_null() || OV_CLOSING {
        return;
    }
    if !s.cfg.anim {
        OV_PENDING = pending;
        ov_finish();
        return;
    }
    let m = s.fm;
    let k = match pending { Some((_, k, _)) => k, None => s.mons[m].cur };
    if let Some(i) = s.ov_rows.iter().position(|(_, mm, kk)| *kk == k && *mm == m) {
        OV_POST = i as f64;
    }
    OV_ZT = 1.0;
    OV_PENDING = pending;
    OV_CLOSING = true;
    ov_kick();
}

unsafe fn ov_finish() {
    let s = g();
    let pending = OV_PENDING.take();
    overview_close();
    if let Some((m, k, h)) = pending {
        s.mons[m].cur = k;
        s.fm = m;
        if !h.is_null() {
            sync_focus(h, true);
            layout();
            focus_win(h);
        } else {
            layout();
            focus_current();
        }
    }
    show_pill();
}

unsafe fn overview_open() {
    let s = g();
    refresh_monitors();
    let m = s.fm;
    let rc = s.mons[m].rc;
    let wa = s.mons[m].wa;
    let (cw_, ch_) = ((rc.right - rc.left) as f64, (rc.bottom - rc.top) as f64);
    // like Niri: current workspace + non-empty ones + one empty workspace at the end
    let first_empty = (0..NWS).find(|&k| s.mons[m].ws[k].cols.is_empty());
    let rows: Vec<usize> = (0..NWS)
        .filter(|&k| k == s.mons[m].cur || !s.mons[m].ws[k].cols.is_empty() || Some(k) == first_empty)
        .collect();
    let (waw, wah) = ((wa.right - wa.left) as f64, (wa.bottom - wa.top) as f64);
    let wcx = (wa.left + wa.right) as f64 / 2.0 - rc.left as f64;
    let wcy = (wa.top + wa.bottom) as f64 / 2.0 - rc.top as f64;
    let (mcx, mcy) = ((wa.left + wa.right) as f64 / 2.0, (wa.top + wa.bottom) as f64 / 2.0);
    let cur_ri = rows.iter().position(|&k| k == s.mons[m].cur).unwrap_or(0);
    OV_GEOM = (wcx, wcy, waw, wah);
    OV_ORG = (rc.left, rc.top);
    OV_NROWS = rows.len();
    OV_W.clear();
    OV_IDX.clear();
    OV_PALE_VIS = false;
    OV_PALE_IDX = usize::MAX;
    OV_CLOSING = false;
    OV_PENDING = None;
    OV_Z = if s.cfg.anim { 1.0 } else { OV_ZOOM };
    OV_ZT = OV_ZOOM;
    OV_POS = cur_ri as f64;
    OV_POST = OV_POS;
    OV_X = 0.0;
    OV_XT = 0.0;
    OV_XMIN = 0.0;
    OV_XMAX = 0.0;
    OV_WIDE.clear();
    if !OV_REG {
        make_class(s.hinst, "NiriWinOverview", Some(ov_proc), null_mut(), true);
        OV_REG = true;
    }
    // nearly invisible full-screen window below the overview: catches wheel/clicks on empty areas
    if !OV_CATCH_REG {
        make_class(s.hinst, "NiriWinOverviewCatch", Some(pale_proc), CreateSolidBrush(0), true);
        OV_CATCH_REG = true;
    }
    let ch = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE, w("NiriWinOverviewCatch").as_ptr(), w("").as_ptr(), WS_POPUP,
                             rc.left, rc.top, cw_ as i32, ch_ as i32, null_mut(), null_mut(), s.hinst, null());
    if !ch.is_null() {
        SetLayeredWindowAttributes(ch, 0, 1, LWA_ALPHA);
        ShowWindow(ch, SW_SHOWNOACTIVATE);
        OV_CATCH = ch;
    }
    let ov = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED, w("NiriWinOverview").as_ptr(), w("").as_ptr(), WS_POPUP,
                             rc.left, rc.top, cw_ as i32, ch_ as i32, null_mut(), null_mut(), s.hinst, null());
    if ov.is_null() {
        if !OV_CATCH.is_null() {
            DestroyWindow(OV_CATCH);
            OV_CATCH = null_mut();
        }
        return;
    }
    SetLayeredWindowAttributes(ov, OV_KEY, 0, LWA_COLORKEY);
    s.ov = ov;
    for (ri, &k) in rows.iter().enumerate() {
        s.ov_rows.push((zeroed(), m, k));
        // horizontal extent of the row: narrow rows are centered, wide ones keep their real view
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for col in s.mons[m].ws[k].cols.iter() {
            for win in col.w.iter() {
                lo = lo.min(win.tx - mcx);
                hi = hi.max(win.tx + win.tw - mcx);
            }
        }
        let wide = hi > lo && (hi - lo) > waw + 1.0;
        let base = if hi > lo && !wide { -(lo + hi) / 2.0 } else { 0.0 };
        if wide {
            OV_XMIN = OV_XMIN.min(lo + waw / 2.0);
            OV_XMAX = OV_XMAX.max(hi - waw / 2.0);
        }
        OV_WIDE.push(wide);
        for (ci, col) in s.mons[m].ws[k].cols.iter().enumerate() {
            for (wi, win) in col.w.iter().enumerate() {
                OV_IDX.push((ri, ci, wi));
                OV_W.push((win.tx - mcx + base, win.ty - mcy, win.tx + win.tw - mcx + base, win.ty + win.th - mcy, ri));
                s.ov_items.push((zeroed(), m, k, win.h));
                let mut th: isize = 0;
                if DwmRegisterThumbnail(ov, win.h, &mut th) < 0 {
                    th = 0;
                } else {
                    let mut pr: DWM_THUMBNAIL_PROPERTIES = zeroed();
                    pr.dwFlags = DWM_TNP_VISIBLE | DWM_TNP_OPACITY;
                    pr.fVisible = 1;
                    pr.opacity = 255;
                    DwmUpdateThumbnailProperties(th, &pr);
                }
                s.ov_thumbs.push(th);
            }
        }
    }
    for mon in s.mons.iter_mut() {
        for ws in mon.ws.iter_mut() {
            for c in ws.cols.iter_mut() {
                for win in c.w.iter_mut() {
                    win.applied = false;
                }
            }
        }
    }
    OV_SEL = ov_row_sel(cur_ri);
    {
        if !OV_PALE_REG {
            make_class(s.hinst, "NiriWinOverviewPale", Some(pale_proc), CreateSolidBrush(0x00FFFFFF), true);
            OV_PALE_REG = true;
        }
        let ph = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE, w("NiriWinOverviewPale").as_ptr(), w("").as_ptr(), WS_POPUP,
                                 rc.left, rc.top, 10, 10, null_mut(), null_mut(), s.hinst, null());
        if !ph.is_null() {
            SetLayeredWindowAttributes(ph, 0, 90, LWA_ALPHA);
            OV_PALE = ph;
        }
    }
    ov_apply();
    ShowWindow(ov, SW_SHOW);
    SetForegroundWindow(ov);
    start_anim();
    ov_kick();
}

unsafe fn overview_click(x: i32, y: i32) {
    let s = g();
    if OV_CLOSING {
        return;
    }
    let inside = |r: &RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    let mut hit: Option<(usize, usize, HWND)> = None;
    for (r, m, k, h) in s.ov_items.iter().rev() {
        if inside(r) {
            hit = Some((*m, *k, *h));
            break;
        }
    }
    let mut row: Option<(usize, usize)> = None;
    if hit.is_none() {
        for (r, m, k) in s.ov_rows.iter() {
            if inside(r) {
                row = Some((*m, *k));
                break;
            }
        }
    }
    if let Some((m, k, h)) = hit {
        overview_begin_close(Some((m, k, h)));
    } else if let Some((m, k)) = row {
        overview_begin_close(Some((m, k, null_mut())));
    } else {
        overview_begin_close(None);
    }
}

unsafe fn mkbrush(c: Rgb) -> HBRUSH {
    CreateSolidBrush((c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16))
}

unsafe extern "system" fn ov_proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_TIMER => {
            if wp == OV_TIMER {
                ov_tick();
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc0 = BeginPaint(hw, &mut ps);
            let s = g();
            let mut cr: RECT = zeroed();
            GetClientRect(hw, &mut cr);
            // double buffer to avoid flicker while animating
            let hdc = CreateCompatibleDC(hdc0);
            let bmp0 = CreateCompatibleBitmap(hdc0, cr.right, cr.bottom);
            let oldb = SelectObject(hdc, bmp0);
            let bg = CreateSolidBrush(OV_KEY);
            FillRect(hdc, &cr, bg);
            DeleteObject(bg);
            let bc = s.cfg.bcol;
            let acc = mkbrush(bc);
            let t = s.cfg.bwidth.max(2);
            let frame = |r: &RECT| {
                for i in 1..=t {
                    let e = RECT { left: r.left - i, top: r.top - i, right: r.right + i, bottom: r.bottom + i };
                    FrameRect(hdc, &e, acc);
                }
            };
            // solid fill under thumbnails so the area is clickable (color-key pixels are click-through)
            let solid = CreateSolidBrush(0x00101010);
            for (r, _m, _k, _h) in s.ov_items.iter() {
                FillRect(hdc, r, solid);
            }
            DeleteObject(solid);
            // outline of the selected window (or empty workspace)
            if OV_SEL.1 == usize::MAX {
                if let Some((r, _, _)) = s.ov_rows.get(OV_SEL.0) {
                    frame(r);
                }
            } else if let Some(i) = OV_IDX.iter().position(|&x| x == OV_SEL) {
                frame(&s.ov_items[i].0);
            }
            DeleteObject(acc);
            BitBlt(hdc0, 0, 0, cr.right, cr.bottom, hdc, 0, 0, SRCCOPY);
            SelectObject(hdc, oldb);
            DeleteObject(bmp0);
            DeleteDC(hdc);
            EndPaint(hw, &ps);
            0
        }
        WM_MOUSEWHEEL => {
            ov_wheel(wp);
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lp & 0xffff) as u16 as i16 as i32;
            let y = ((lp >> 16) & 0xffff) as u16 as i16 as i32;
            overview_click(x, y);
            0
        }
        WM_KEYDOWN => {
            let k = wp as u32;
            if k == VK_ESCAPE as u32 {
                overview_begin_close(None);
            } else if k == VK_RETURN as u32 {
                let s = g();
                if let Some((_, m, kk)) = s.ov_rows.get(OV_SEL.0).copied() {
                    let h = OV_IDX.iter().position(|&x| x == OV_SEL).map(|i| s.ov_items[i].3).unwrap_or(null_mut());
                    overview_begin_close(Some((m, kk, h)));
                }
            } else if k == VK_UP as u32 || k == 'K' as u32 {
                ov_move_v(-1);
            } else if k == VK_DOWN as u32 || k == 'J' as u32 {
                ov_move_v(1);
            } else if k == VK_LEFT as u32 || k == 'H' as u32 {
                ov_move_h(-1);
            } else if k == VK_RIGHT as u32 || k == 'L' as u32 {
                ov_move_h(1);
            }
            0
        }
        WM_ACTIVATE => {
            if (wp & 0xffff) == 0 && g().ov == hw {
                overview_close();
            }
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}

// ---------- reload / exit ----------
unsafe fn reload_config(notify: bool) {
    unreg_hotkeys();
    load_config();
    let fail = if g().enabled && !g().hk_off { reg_hotkeys() } else { String::new() };
    apply_border_color();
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
        balloon("NiriWin", &format!("Failed to register hotkeys:\n{}", fail));
    } else if notify {
        balloon("NiriWin", "Config reloaded");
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
        ("pill_light", ["F2F3F7", "C4C7D0", "1C1D23", "0A6CFF", "AEB2BE", "C4C7D0", "FFFFFF"])
    } else {
        ("pill", ["1C1D23", "3A3C46", "E8EAF0", "3EA6FF", "545864", "464954", "0E1016"])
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
    let ux = LoadLibraryW(w("uxtheme.dll").as_ptr());
    if ux.is_null() {
        return;
    }
    if let Some(f) = GetProcAddress(ux, 135usize as *const u8) {
        let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
        f(1);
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
    add(MF_STRING, M_RELOAD, "Reload config");
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    add(MF_STRING | if s.enabled { 0 } else { MF_CHECKED }, M_TOGGLE, "Disable");
    add(MF_STRING | if autostart_on() { MF_CHECKED } else { 0 }, M_AUTOSTART, "Run at startup");
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    add(MF_STRING, M_EXIT, "Exit");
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
                T_ANIM => step(),
                T_SCAN => {
                    KillTimer(hw, T_SCAN);
                    scan(false);
                }
                T_POLL => scan(false),
                T_PILL => hide_pill(),
                T_DRAG => drag_tick(),
                T_BORDER => {
                    update_border();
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
            KillTimer(hw, T_DRAG);
            refresh_monitors();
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
    unsafe {
        let hi = GetModuleHandleW(null());
        let mtx = CreateMutexW(null(), 1, w("NiriWin_SingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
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
                gap: 4, outer: 4, center_always: false, max_stack: 3, defw: 0.5, presets: vec![0.5], anim: true, speed: 16.0,
                ign_exe: String::new(), ign_cls: String::new(), remember_pos: true, remember_width: true, bcol: rgb0, bwidth: 1, bg: rgb0, border: rgb0,
                text: rgb0, accent: rgb0, dots: rgb0, divider: rgb0, badge: rgb0, opacity: 95, duration: 1500,
                heights: vec![0.5], rules: Vec::new(), edge: 24, edge_speed: 20.0, wheel: 160.0,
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
            balloon("NiriWin", &format!("Failed to register hotkeys:\n{}", fail));
        }
        for ev in [EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE, EVENT_OBJECT_DESTROY, 0x8018, EVENT_SYSTEM_FOREGROUND,
                   EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND] {
            let hk = SetWinEventHook(ev, ev, null_mut(), Some(win_evt), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            g().hooks.push(hk);
        }
        g().hmouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hi, 0);
        scan(true);
        SetTimer(hm, T_POLL, 1000, None);
        SetTimer(hm, T_BORDER, 40, None);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        CloseHandle(mtx);
    }
}
