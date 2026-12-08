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
const M_RELOAD: usize = 203;
const M_TOGGLE: usize = 201;
const M_AUTOSTART: usize = 204;
const M_EXIT: usize = 207;
const T_ANIM: usize = 1;
const T_SCAN: usize = 2;
const T_POLL: usize = 3;
const T_PILL: usize = 4;
const T_BORDER: usize = 5;
const NWS: usize = 9;
const A_FOCUS_LEFT: usize = 0;
const A_FOCUS_RIGHT: usize = 1;
const A_MOVE_COL_LEFT: usize = 2;
const A_MOVE_COL_RIGHT: usize = 3;
const A_CYCLE_WIDTH: usize = 4;
const A_FLOAT: usize = 5;
const A_WS1: usize = 6;
const A_MV1: usize = 15;
const A_COUNT: usize = 24;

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
}

struct Cfg {
    gap: i32,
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
}

#[derive(PartialEq, Clone, Copy)]
struct PillSt {
    on: i32,
    ws: usize,
    cnt: i32,
    act: i32,
    pct: i32,
    wa: i32,
}

struct State {
    ws: Vec<Ws>,
    cur: usize,
    cam_y: f64,
    cam_t: f64,
    floats: Vec<HWND>,
    minimized: Vec<(HWND, usize, usize, f64)>,
    enabled: bool,
    cfg: Cfg,
    binds: [(u32, u32); A_COUNT],
    hmain: HWND,
    hpill: HWND,
    hborder: HWND,
    hinst: HINSTANCE,
    ini: Vec<u16>,
    wa: RECT,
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
    tb_created: u32,
    hooks: Vec<HWINEVENTHOOK>,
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
        _ => format!("move_to_workspace_{}", i - 14),
    }
}
fn act_def(i: usize) -> String {
    match i {
        0 => "Alt+A".into(),
        1 => "Alt+S".into(),
        2 => "Alt+Shift+A".into(),
        3 => "Alt+Shift+S".into(),
        4 => "Alt+D".into(),
        5 => "Alt+V".into(),
        6..=14 => format!("Alt+{}", i - 5),
        _ => format!("Alt+Shift+{}", i - 14),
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
    GetWindowRect(h, &mut r);
    GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi) != 0
        && r.left <= mi.rcMonitor.left && r.top <= mi.rcMonitor.top
        && r.right >= mi.rcMonitor.right && r.bottom >= mi.rcMonitor.bottom
}

fn find_all(h: HWND) -> Option<(usize, usize, usize)> {
    if h.is_null() {
        return None;
    }
    let s = g();
    for k in 0..NWS {
        for (c, col) in s.ws[k].cols.iter().enumerate() {
            for (i, win) in col.w.iter().enumerate() {
                if win.h == h {
                    return Some((k, c, i));
                }
            }
        }
    }
    None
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
        "COMMA" => VK_OEM_COMMA, "PERIOD" => VK_OEM_PERIOD, "MINUS" => VK_OEM_MINUS,
        "EQUAL" => VK_OEM_PLUS, "SEMICOLON" => VK_OEM_1, "SLASH" => VK_OEM_2, "GRAVE" => VK_OEM_3,
        "LEFTBRACKET" => VK_OEM_4, "BACKSLASH" => VK_OEM_5, "RIGHTBRACKET" => VK_OEM_6, "QUOTE" => VK_OEM_7,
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

unsafe fn load_config() {
    let s = g();
    let ini = s.ini.clone();
    let c = &mut s.cfg;
    c.gap = gp_int("general", "gap", 4, &ini).max(0);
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
    c.bg = gp_col("pill", "background", "1C1D23", &ini);
    c.border = gp_col("pill", "border", "3A3C46", &ini);
    c.text = gp_col("pill", "text", "E8EAF0", &ini);
    c.accent = gp_col("pill", "accent", "3EA6FF", &ini);
    c.dots = gp_col("pill", "dots", "545864", &ini);
    c.divider = gp_col("pill", "divider", "464954", &ini);
    c.badge = gp_col("pill", "badge_text", "0E1016", &ini);
    c.opacity = gp_int("pill", "opacity", 95, &ini).clamp(10, 100);
    c.duration = gp_int("pill", "duration", 1500, &ini).max(200) as u32;
    c.bcol = gp_col("border", "color", "FFFFFF", &ini);
    c.bwidth = gp_int("border", "width", 1, &ini).clamp(0, 8);
    s.pill_st.on = -1;
    for i in 0..A_COUNT {
        let v = gp_str("binds", &act_name(i), &act_def(i), &ini);
        s.binds[i] = parse_combo(&v);
    }
}

unsafe fn unreg_hotkeys() {
    for i in 0..A_COUNT {
        UnregisterHotKey(g().hmain, i as i32 + 1);
    }
}

unsafe fn reg_hotkeys() -> String {
    let s = g();
    let mut fail = String::new();
    for i in 0..A_COUNT {
        let (m, vk) = s.binds[i];
        if vk != 0 && RegisterHotKey(s.hmain, i as i32 + 1, m, vk) == 0 {
            fail.push_str(&act_name(i));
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

fn del_col(c: usize) {
    let ws = &mut g().ws[g().cur];
    ws.cols.remove(c);
    if c < ws.fcol {
        ws.fcol -= 1;
    }
    if ws.fcol >= ws.cols.len() {
        ws.fcol = ws.cols.len().saturating_sub(1);
    }
}

fn remove_win(c: usize, i: usize) {
    let ws = &mut g().ws[g().cur];
    ws.cols[c].w.remove(i);
    if ws.cols[c].w.is_empty() {
        del_col(c);
        return;
    }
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

unsafe fn add_win(h: HWND, at_end: bool, frac: f64) {
    if IsZoomed(h) != 0 {
        ShowWindow(h, SW_RESTORE);
    }
    let win = new_win(h);
    let s = g();
    let ws = &mut s.ws[s.cur];
    let pos = if at_end || ws.cols.is_empty() { ws.cols.len() } else { ws.fcol + 1 };
    ws.cols.insert(pos, Col { w: vec![win], focus: 0, frac, prevfrac: frac });
    if !at_end || ws.cols.len() == 1 {
        ws.fcol = pos;
    }
}

unsafe fn add_win_restored(h: HWND, k: usize, c: usize, frac: f64) {
    if IsZoomed(h) != 0 {
        ShowWindow(h, SW_RESTORE);
    }
    let win = new_win(h);
    let ws = &mut g().ws[k];
    let pos = c.min(ws.cols.len());
    ws.cols.insert(pos, Col { w: vec![win], focus: 0, frac, prevfrac: frac });
    if ws.cols.len() == 1 {
        ws.fcol = 0;
    } else if pos <= ws.fcol {
        ws.fcol += 1;
    }
}

fn set_ws(k: usize) {
    g().cur = k;
}

fn sync_focus(fg: HWND, allow_switch: bool) {
    if fg.is_null() {
        return;
    }
    let found = find_all(fg).or_else(|| find_all(unsafe { GetAncestor(fg, GA_ROOTOWNER) }));
    if let Some((k, c, i)) = found {
        if k != g().cur {
            if !allow_switch {
                return;
            }
            set_ws(k);
        }
        let ws = &mut g().ws[k];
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
    let ws = &s.ws[s.cur];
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
    let wa = s.wa;
    let hs = (wa.bottom - wa.top) as f64;
    let total: usize = s.ws.iter().map(|w| w.cols.iter().map(|c| c.w.len()).sum::<usize>()).sum();
    let mut moving = false;
    let mut dp = if total > 0 { BeginDeferWindowPos(total as i32) } else { null_mut() };
    let park_y = GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN) + 100;
    let (mut cam, camt) = (s.cam_y, s.cam_t);
    ease(&mut cam, camt, a, &mut moving);
    s.cam_y = cam;
    for k in 0..NWS {
        let off = k as f64 * hs - cam;
        for col in s.ws[k].cols.iter_mut() {
            for win in col.w.iter_mut() {
                ease(&mut win.cx, win.tx, a, &mut moving);
                ease(&mut win.cy, win.ty, a, &mut moving);
                ease(&mut win.cw, win.tw, a, &mut moving);
                ease(&mut win.ch, win.th, a, &mut moving);
                if IsZoomed(win.h) != 0 || IsIconic(win.h) != 0 || fullscreen(win.h) {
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
                if vx + vw <= wa.left || vx >= wa.right || vy + vh <= wa.top || vy >= wa.bottom {
                    oy = park_y;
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

unsafe fn draw_pill(wsn: usize, cnt: i32, act: i32, pct: i32) {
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
    let s2 = w(&if pct > 0 { format!("{}%", pct) } else { "\u{2014}".to_string() });
    let n = cnt.min(8);
    let ad = (if cnt > 0 { act - 1 } else { -1 }).min(n - 1);

    let sdc = GetDC(null_mut());
    let dc = CreateCompatibleDC(sdc);
    let mut lf: LOGFONTW = zeroed();
    lf.lfQuality = ANTIALIASED_QUALITY as u8;
    for (i, c) in "Segoe UI".encode_utf16().enumerate() {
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
    let wa = s.wa;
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
    let fg = GetForegroundWindow();
    let fs = !fg.is_null() && fg != s.hpill && fg != s.hmain && !is_shell_wnd(fg) && fullscreen(fg);
    let on = s.enabled && !fs;
    let ws = &s.ws[s.cur];
    let (mut cnt, mut act, mut pct) = (0i32, 0i32, 0i32);
    if !ws.cols.is_empty() {
        for (c, col) in ws.cols.iter().enumerate() {
            if c < ws.fcol {
                act += col.w.len() as i32;
            }
            cnt += col.w.len() as i32;
        }
        act += ws.cols[ws.fcol].focus as i32 + 1;
        pct = (ws.cols[ws.fcol].frac * 100.0).round() as i32;
    }
    let wa = s.wa.left + s.wa.right * 31 + s.wa.bottom * 131;
    let st = PillSt { on: on as i32, ws: s.cur, cnt, act, pct, wa };
    if st == s.pill_st {
        return;
    }
    s.pill_st = st;
    if !on {
        ShowWindow(s.hpill, SW_HIDE);
        return;
    }
    draw_pill(s.cur + 1, cnt, act, pct);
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

unsafe fn update_border() {
    let s = g();
    if s.hborder.is_null() {
        return;
    }
    if s.hk_off {
        if !s.b_target.is_null() {
            ShowWindow(s.hborder, SW_HIDE);
            s.b_target = null_mut();
        }
        return;
    }
    let mut target: HWND = null_mut();
    let ws = &s.ws[s.cur];
    if s.enabled && s.cfg.bwidth > 0 && !ws.cols.is_empty() {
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
            if let Some(col) = ws.cols.get(ws.fcol) {
                let t = col.w[col.focus].h;
                let (mut p1, mut p2) = (0u32, 0u32);
                GetWindowThreadProcessId(fg, &mut p1);
                GetWindowThreadProcessId(t, &mut p2);
                if p1 != 0 && p1 == p2 {
                    f = Some((s.cur, ws.fcol, col.focus));
                }
            }
        }
        if let Some((k, c, i)) = f {
            if k == s.cur {
                target = s.ws[k].cols[c].w[i].h;
                if s.ws[k].fcol != c || s.ws[k].cols[c].focus != i {
                    s.ws[k].fcol = c;
                    s.ws[k].cols[c].focus = i;
                }
            }
        }
    }
    let mut e: RECT = zeroed();
    if !target.is_null() {
        if IsWindow(target) == 0 || IsWindowVisible(target) == 0 || IsIconic(target) != 0 || cloaked(target) {
            target = null_mut();
        } else if DwmGetWindowAttribute(target, DWMWA_EXTENDED_FRAME_BOUNDS as _, &mut e as *mut RECT as *mut _, size_of::<RECT>() as u32) < 0 {
            GetWindowRect(target, &mut e);
        }
        if !target.is_null() && (e.right <= s.wa.left || e.left >= s.wa.right || e.bottom <= s.wa.top || e.top >= s.wa.bottom) {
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
fn layout_one(k: usize) {
    let s = g();
    let wa = s.wa;
    let gap = s.cfg.gap as f64;
    let ws = &mut s.ws[k];
    if ws.cols.is_empty() {
        return;
    }
    if ws.fcol >= ws.cols.len() {
        ws.fcol = ws.cols.len() - 1;
    }
    let avail = (wa.right - wa.left) as f64 - 2.0 * gap;
    let hh = (wa.bottom - wa.top) as f64 - 2.0 * gap;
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
    if cw[f] >= avail || sx[f] < ws.view {
        ws.view = sx[f];
    } else if sx[f] + cw[f] > ws.view + avail {
        ws.view = sx[f] + cw[f] - avail;
    }
    if total <= avail {
        ws.view = 0.0;
    } else if ws.view > total - avail {
        ws.view = total - avail;
    }
    if ws.view < 0.0 {
        ws.view = 0.0;
    }
    let view = ws.view;
    for (c, col) in ws.cols.iter_mut().enumerate() {
        let n = col.w.len() as f64;
        let h = ((hh - (n - 1.0) * gap) / n).max(80.0);
        for (i, win) in col.w.iter_mut().enumerate() {
            win.tx = wa.left as f64 + gap + sx[c] - view;
            win.ty = wa.top as f64 + gap + i as f64 * (h + gap);
            win.tw = cw[c];
            win.th = h;
        }
    }
}

unsafe fn layout() {
    let s = g();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut s.wa as *mut RECT as *mut _, 0);
    for k in 0..NWS {
        layout_one(k);
    }
    let s = g();
    s.cam_t = s.cur as f64 * (s.wa.bottom - s.wa.top) as f64;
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
    let mut lost = false;
    let save = g().cur;
    for k in 0..NWS {
        set_ws(k);
        let mut c = g().ws[k].cols.len();
        while c > 0 {
            c -= 1;
            if c >= g().ws[k].cols.len() {
                continue;
            }
            let mut i = g().ws[k].cols[c].w.len();
            while i > 0 {
                i -= 1;
                let col_len = g().ws[k].cols.get(c).map(|x| x.w.len()).unwrap_or(0);
                if i >= col_len {
                    continue;
                }
                let h = g().ws[k].cols[c].w[i].h;
                if !alive(h) {
                    if (g().cfg.remember_pos || g().cfg.remember_width) && IsWindow(h) != 0 && IsIconic(h) != 0 {
                        let fr = g().ws[k].cols[c].frac;
                        g().minimized.retain(|r| r.0 != h);
                        g().minimized.push((h, k, c, fr));
                    }
                    if k == save && c == g().ws[k].fcol && i == g().ws[k].cols[c].focus {
                        lost = true;
                    }
                    remove_win(c, i);
                }
            }
        }
    }
    set_ws(save);
    g().floats.retain(|&h| IsWindow(h) != 0);
    g().minimized.retain(|r| IsWindow(r.0) != 0);
    let mut ctx = EnumCtx { found: Vec::new() };
    EnumWindows(Some(enum_cb), &mut ctx as *mut EnumCtx as LPARAM);
    for h in ctx.found {
        let rec = if g().cfg.remember_pos || g().cfg.remember_width { g().minimized.iter().position(|r| r.0 == h) } else { None };
        let defw = g().cfg.defw;
        if let Some(p) = rec {
            let (_, k, c, fr) = g().minimized.remove(p);
            let frac = if g().cfg.remember_width { fr } else { defw };
            if g().cfg.remember_pos {
                add_win_restored(h, k, c, frac);
            } else {
                add_win(h, initial, frac);
            }
        } else {
            add_win(h, initial, defw);
        }
    }
    let fg = GetForegroundWindow();
    sync_focus(fg, false);
    let s = g();
    if lost && !s.ws[s.cur].cols.is_empty() && is_shell_wnd(fg) {
        focus_current();
    }
    layout();
}

// ---------- actions ----------
unsafe fn switch_ws(n: usize) {
    if n == g().cur || n >= NWS {
        return;
    }
    set_ws(n);
    layout();
    focus_current();
}

unsafe fn move_to_ws(n: usize) {
    let s = g();
    if n == s.cur || n >= NWS || s.ws[s.cur].cols.is_empty() {
        return;
    }
    let cur = s.cur;
    let fc = s.ws[cur].fcol;
    let fi = s.ws[cur].cols[fc].focus;
    let (frac, pf) = (s.ws[cur].cols[fc].frac, s.ws[cur].cols[fc].prevfrac);
    let mut win = s.ws[cur].cols[fc].w[fi];
    remove_win(fc, fi);
    win.cy -= (n as f64 - cur as f64) * (s.wa.bottom - s.wa.top) as f64;
    let t = &mut s.ws[n];
    let pos = if t.cols.is_empty() { 0 } else { t.fcol + 1 };
    t.cols.insert(pos, Col { w: vec![win], focus: 0, frac, prevfrac: pf });
    t.fcol = pos;
    layout();
    focus_current();
}

unsafe fn do_action(a: usize) {
    if a >= A_MV1 {
        move_to_ws(a - A_MV1);
        return;
    }
    if a >= A_WS1 {
        switch_ws(a - A_WS1);
        return;
    }
    let s = g();
    let cur = s.cur;
    if a == A_FLOAT {
        let h = GetForegroundWindow();
        if h.is_null() {
            return;
        }
        if let Some(p) = s.floats.iter().position(|&x| x == h) {
            s.floats.remove(p);
            scan(false);
        } else if let Some((k, c, i)) = find_all(h) {
            if k == cur {
                s.floats.push(h);
                remove_win(c, i);
                layout();
            }
        }
        return;
    }
    if s.ws[cur].cols.is_empty() {
        return;
    }
    let n = s.ws[cur].cols.len();
    let mut refocus = false;
    match a {
        A_FOCUS_LEFT => {
            if s.ws[cur].fcol > 0 {
                s.ws[cur].fcol -= 1;
            }
            refocus = true;
        }
        A_FOCUS_RIGHT => {
            if s.ws[cur].fcol + 1 < n {
                s.ws[cur].fcol += 1;
            }
            refocus = true;
        }
        A_MOVE_COL_LEFT | A_MOVE_COL_RIGHT => {
            let f = s.ws[cur].fcol;
            let t = if a == A_MOVE_COL_LEFT { f.wrapping_sub(1) } else { f + 1 };
            if t >= n {
                return;
            }
            s.ws[cur].cols.swap(f, t);
            s.ws[cur].fcol = t;
        }
        A_CYCLE_WIDTH => {
            let f = s.ws[cur].fcol;
            let fr = s.ws[cur].cols[f].frac;
            let next = s.cfg.presets.iter().copied().find(|&p| p > fr + 0.005).unwrap_or(s.cfg.presets[0]);
            s.ws[cur].cols[f].frac = next;
        }
        _ => {}
    }
    layout();
    if refocus {
        focus_current();
    }
}

// ---------- reload / exit ----------
unsafe fn reload_config(notify: bool) {
    unreg_hotkeys();
    load_config();
    let fail = if g().enabled && !g().hk_off { reg_hotkeys() } else { String::new() };
    apply_border_color();
    for ws in g().ws.iter_mut() {
        for c in ws.cols.iter_mut() {
            for win in c.w.iter_mut() {
                win.applied = false;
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
    let wa = s.wa;
    let mut n = 0;
    for ws in s.ws.iter() {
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
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut s.wa as *mut RECT as *mut _, 0);
        restore_all();
        for ws in s.ws.iter_mut() {
            *ws = Ws::default();
        }
        s.cur = 0;
        s.cam_y = 0.0;
        s.cam_t = 0.0;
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
    if !fg.is_null() && fg != s.hmain && !is_shell_wnd(fg) {
        off = fullscreen(fg);
    }
    if off != s.hk_off {
        s.hk_off = off;
        if off {
            unreg_hotkeys();
        } else {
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
            if wp >= 1 && wp <= A_COUNT {
                do_action(wp - 1);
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
            SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut s.wa as *mut RECT as *mut _, 0);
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
        path.push_str("niriwin.ini");
        let mut qf = 0i64;
        QueryPerformanceFrequency(&mut qf);
        timeBeginPeriod(1);
        let rgb0 = Rgb::default();
        G = Some(State {
            ws: (0..NWS).map(|_| Ws::default()).collect(),
            cur: 0, cam_y: 0.0, cam_t: 0.0, floats: Vec::new(), minimized: Vec::new(), enabled: true,
            cfg: Cfg {
                gap: 4, defw: 0.5, presets: vec![0.5], anim: true, speed: 16.0,
                ign_exe: String::new(), ign_cls: String::new(), remember_pos: true, remember_width: true, bcol: rgb0, bwidth: 1, bg: rgb0, border: rgb0,
                text: rgb0, accent: rgb0, dots: rgb0, divider: rgb0, badge: rgb0, opacity: 95, duration: 1500,
            },
            binds: [(0, 0); A_COUNT],
            hmain: null_mut(), hpill: null_mut(), hborder: null_mut(), hinst: hi, ini: w(&path),
            wa: zeroed(), qf, qlast: 0, anim_on: false, pill_visible: false,
            pill_st: PillSt { on: -1, ws: 0, cnt: 0, act: 0, pct: 0, wa: 0 },
            b_target: null_mut(), b_rect: zeroed(), b_w: 0, b_brush: null_mut(),
            hk_off: false,
            tb_created: RegisterWindowMessageW(w("TaskbarCreated").as_ptr()), hooks: Vec::new(),
        });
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
        let s = g();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut s.wa as *mut RECT as *mut _, 0);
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
