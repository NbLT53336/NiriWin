// Extra features: focus follows mouse, hotkey cheat sheet
use super::*;

// ---------- focus follows mouse ----------
static mut FFM_LAST: POINT = POINT { x: -1, y: -1 };

pub(crate) unsafe fn ffm_tick() {
    let s = g();
    if !s.cfg.ffm || !s.enabled || !s.ov.is_null() || s.drag.is_some() || s.drag_down || s.hk_off {
        return;
    }
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    if p.x == FFM_LAST.x && p.y == FFM_LAST.y {
        return; // react to mouse movement only
    }
    FFM_LAST = p;
    // do not steal focus while a button is held (selection, drag, menu)
    if GetAsyncKeyState(VK_LBUTTON as i32) < 0 || GetAsyncKeyState(VK_RBUTTON as i32) < 0 {
        return;
    }
    let h = WindowFromPoint(p);
    if h.is_null() {
        return;
    }
    let root = GetAncestor(h, GA_ROOT);
    let f = find_all(root).or_else(|| find_all(GetAncestor(root, GA_ROOTOWNER)));
    if let Some((m, k, c, i)) = f {
        if k != s.mons[m].cur {
            return;
        }
        let target = s.mons[m].ws[k].cols[c].w[i].h;
        let fg = GetForegroundWindow();
        if fg == target || GetAncestor(fg, GA_ROOTOWNER) == target {
            return;
        }
        focus_win(target);
    }
}

// ---------- hotkey cheat sheet ----------
static mut HELP: HWND = null_mut();
static mut HELP_LINES: Vec<(u8, String, String)> = Vec::new(); // (0 heading, 1 entry, combo, text)
static mut HELP_K: f64 = 1.0; // shrink factor for small screens
static mut HELP_COLS: (i32, i32, i32, i32, i32) = (0, 0, 0, 0, 0); // rows, colw, comboW, rowH, pad

unsafe fn col_rgb(c: Rgb) -> u32 {
    (c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16)
}

unsafe fn build_lines() {
    let ini = g().ini.clone();
    let lines = &mut *std::ptr::addr_of_mut!(HELP_LINES);
    lines.clear();
    for (en, ru, list) in settings::groups() {
        lines.push((0, t(en, ru).to_string(), String::new()));
        for a in list {
            // numbered series (workspace 1..9) are shown once
            let first_of_series = matches!(a, 6 | 15 | 55);
            let in_series = matches!(a, 7..=14 | 16..=23 | 56..=63);
            if in_series {
                continue;
            }
            let v = gp_str(act_sec(a), &act_name(a), &act_def(a), &ini);
            let mut combos: Vec<String> = settings::split_combos(&v).into_iter().filter(|c| !c.is_empty()).map(|c| settings::combo_disp(&c)).collect();
            if combos.is_empty() {
                continue;
            }
            let (e, r) = settings::act_text(a);
            let mut text = loc(&e, &r);
            if first_of_series {
                for c in combos.iter_mut() {
                    if c.ends_with('1') {
                        c.pop();
                        c.push_str("1…9");
                    }
                }
                text = text.replace(" 1", " 1–9");
            }
            lines.push((1, combos.join(",  "), text));
        }
    }
}

unsafe fn text_width(dc: HDC, s: &str) -> i32 {
    let v: Vec<u16> = s.encode_utf16().collect();
    let mut size: SIZE = zeroed();
    GetTextExtentPoint32W(dc, v.as_ptr(), v.len() as i32, &mut size);
    size.cx
}

unsafe fn mkfont(h: i32, bold: bool) -> HFONT {
    CreateFontW(-h, 0, 0, 0, if bold { 600 } else { 400 }, 0, 0, 0, 1, 0, 0, 5, 0, w("Segoe UI").as_ptr())
}

pub(crate) unsafe fn show_help() {
    if !HELP.is_null() {
        DestroyWindow(HELP);
        HELP = null_mut();
        return;
    }
    let s = g();
    build_lines();
    let lines = &*std::ptr::addr_of!(HELP_LINES);
    let dpi = GetDpiForSystem() as i32;
    let sc = |v: i32| v * dpi / 96;
    let fm = &s.mons[s.fm];
    let rc = fm.rc;
    let (max_w, max_h) = (rc.right - rc.left - sc(20), fm.wa.bottom - fm.wa.top - sc(20));
    let ncols = 2;
    let per = (lines.len() as i32 + ncols - 1) / ncols;
    let dc = GetDC(null_mut());
    let mut k = 1.0f64;
    let (ww, hh) = loop {
        // measured with the very fonts that will draw, so nothing gets cut off
        let z = |v: i32| (v as f64 * dpi as f64 * k / 96.0).round() as i32;
        let (f, fb) = (mkfont(z(15), false), mkfont(z(15), true));
        let old = SelectObject(dc, fb);
        let (mut combo_w, mut text_w, mut head_w) = (0, 0, 0);
        for (kind, a, b) in lines.iter() {
            SelectObject(dc, fb);
            if *kind == 0 {
                head_w = head_w.max(text_width(dc, a));
            } else {
                combo_w = combo_w.max(text_width(dc, a));
                SelectObject(dc, f);
                text_w = text_w.max(text_width(dc, b));
            }
        }
        SelectObject(dc, old);
        DeleteObject(f);
        DeleteObject(fb);
        combo_w += z(34); // 10 of it is the gap before the description
        text_w = (text_w + z(12)).max(head_w - combo_w);
        let colw = combo_w + text_w;
        let ww = ncols * colw + (ncols - 1) * z(24) + 2 * z(24);
        let hh = per * z(26) + 2 * z(24) + z(30);
        if (ww <= max_w && hh <= max_h) || k < 0.45 {
            HELP_COLS = (per, colw, combo_w, z(26), z(24));
            break (ww, hh);
        }
        k *= (max_w as f64 / ww as f64).min(max_h as f64 / hh as f64).min(0.97);
    };
    ReleaseDC(null_mut(), dc);
    HELP_K = k;
    let (x, y) = (rc.left + ((rc.right - rc.left) - ww) / 2, rc.top + ((rc.bottom - rc.top) - hh) / 2);
    static mut REG: bool = false;
    if !REG {
        make_class(s.hinst, "NiriWinHelp", Some(help_proc), null_mut(), true);
        REG = true;
    }
    let hw = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w("NiriWinHelp").as_ptr(), w("NiriWin").as_ptr(), WS_POPUP,
                             x, y, ww, hh, null_mut(), null_mut(), s.hinst, null());
    if hw.is_null() {
        return;
    }
    let rgn = CreateRoundRectRgn(0, 0, ww + 1, hh + 1, sc(16), sc(16));
    SetWindowRgn(hw, rgn, 1);
    HELP = hw;
    ShowWindow(hw, SW_SHOW);
    SetForegroundWindow(hw);
}

unsafe extern "system" fn help_proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hw, &mut ps);
            let s = g();
            let mut rc: RECT = zeroed();
            GetClientRect(hw, &mut rc);
            let br = CreateSolidBrush(col_rgb(s.cfg.bg));
            FillRect(dc, &rc, br);
            DeleteObject(br);
            let dpi = GetDpiForSystem() as i32;
            let sc = |v: i32| (v as f64 * dpi as f64 * HELP_K / 96.0).round() as i32;
            let (f, fb) = (mkfont(sc(15), false), mkfont(sc(15), true));
            SetBkMode(dc, TRANSPARENT as i32);
            let (per, colw, combo_w, rowh, pad) = HELP_COLS;
            let lines = &*std::ptr::addr_of!(HELP_LINES);
            let old = SelectObject(dc, f);
            for (i, (kind, a, b)) in lines.iter().enumerate() {
                let (col, row) = (i as i32 / per, i as i32 % per);
                let x = pad + col * (colw + sc(24));
                let y = pad + row * rowh;
                if *kind == 0 {
                    SelectObject(dc, fb);
                    SetTextColor(dc, col_rgb(s.cfg.accent));
                    let mut r = RECT { left: x, top: y, right: x + colw, bottom: y + rowh };
                    let v: Vec<u16> = a.encode_utf16().collect();
                    DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut r, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
                } else {
                    SelectObject(dc, fb);
                    SetTextColor(dc, col_rgb(s.cfg.text));
                    let mut r = RECT { left: x, top: y, right: x + combo_w - sc(10), bottom: y + rowh };
                    let v: Vec<u16> = a.encode_utf16().collect();
                    DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut r, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
                    SelectObject(dc, f);
                    let mut r = RECT { left: x + combo_w, top: y, right: x + colw, bottom: y + rowh };
                    let v: Vec<u16> = b.encode_utf16().collect();
                    DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut r, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
                }
            }
            SetTextColor(dc, col_rgb(s.cfg.divider));
            let hint = t("Press any key to close", "Нажмите любую клавишу, чтобы закрыть");
            let mut r = RECT { left: pad, top: rc.bottom - sc(34), right: rc.right - pad, bottom: rc.bottom - sc(8) };
            let v: Vec<u16> = hint.encode_utf16().collect();
            SelectObject(dc, f);
            DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            SelectObject(dc, old);
            DeleteObject(f);
            DeleteObject(fb);
            EndPaint(hw, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            DestroyWindow(hw);
            0
        }
        WM_ACTIVATE if (wp & 0xffff) == 0 => {
            DestroyWindow(hw);
            0
        }
        WM_DESTROY => {
            if HELP == hw {
                HELP = null_mut();
            }
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}

// ---------- export / import ----------
use windows_sys::Win32::UI::Controls::Dialogs::*;

fn ini_path() -> String {
    from_w(&g().ini)
}
fn ini_dir() -> String {
    let p = ini_path();
    p.rsplit_once('\\').map(|x| x.0.to_string()).unwrap_or_default()
}

unsafe fn file_dialog(owner: HWND, save: bool, init_dir: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 520];
    for (i, c) in name.encode_utf16().take(500).enumerate() {
        buf[i] = c;
    }
    let filter: Vec<u16> = format!("{} (*.ini)\0*.ini\0\0", t("NiriWin settings", "Настройки NiriWin")).encode_utf16().collect();
    let dir = w(init_dir);
    let ext = w("ini");
    let title = w(if save { t("Save settings", "Сохранить настройки") } else { t("Load settings", "Загрузить настройки") });
    let mut ofn: OPENFILENAMEW = zeroed();
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrInitialDir = dir.as_ptr();
    ofn.lpstrTitle = title.as_ptr();
    ofn.lpstrDefExt = ext.as_ptr();
    ofn.Flags = OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
    let ok = if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) };
    if ok != 0 { Some(from_w(&buf)) } else { None }
}

pub(crate) unsafe fn export_config(owner: HWND) {
    let (init, def) = (ini_dir(), "NiriWin-backup.ini");
    if let Some(dst) = file_dialog(owner, true, &init, def) {
        if let Err(e) = std::fs::copy(ini_path(), &dst) {
            log_line(&format!("export to {dst} failed: {e}"));
            balloon("NiriWin", t("Could not save the file", "Не удалось сохранить файл"));
        } else {
            balloon("NiriWin", t("Settings saved", "Настройки сохранены"));
        }
    }
}

unsafe fn load_from(src: &str) -> bool {
    let ok = std::fs::copy(src, ini_path()).map_err(|e| log_line(&format!("loading {src} failed: {e}"))).is_ok();
    if ok {
        reload_config(false);
        balloon("NiriWin", t("Settings loaded", "Настройки загружены"));
    } else {
        balloon("NiriWin", t("Could not load the file", "Не удалось загрузить файл"));
    }
    ok
}

pub(crate) unsafe fn import_config(owner: HWND) -> bool {
    let init = ini_dir();
    file_dialog(owner, false, &init, "").map(|src| load_from(&src)).unwrap_or(false)
}

// pick a program in Explorer; returns the full path
pub(crate) unsafe fn pick_exe(owner: HWND) -> Option<String> {
    let mut buf = [0u16; 520];
    let filter: Vec<u16> = format!("{} (*.exe)\0*.exe\0\0", t("Programs", "Программы")).encode_utf16().collect();
    let title = w(t("Choose a program", "Выберите программу"));
    let mut ofn: OPENFILENAMEW = zeroed();
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST;
    if GetOpenFileNameW(&mut ofn) != 0 { Some(from_w(&buf)) } else { None }
}
