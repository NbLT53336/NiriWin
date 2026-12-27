// Status pill: the workspace indicator that fades in over the screen.
use super::*;

// ---------- status pill ----------
pub(crate) fn blend(im: &mut [u8], iw: i32, ih: i32, cx: f64, cy: f64, hx: f64, hy: f64, r: f64, c: Rgb, alpha: f64) {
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

pub(crate) const MAX_MON: usize = 8;
// monitor 1 keeps the plain "1".."9" keys of older configs, the others use "2.1" and so on
pub(crate) fn ws_name_key(m: usize, k: usize) -> String {
    if m == 0 { k.to_string() } else { format!("{}.{}", m + 1, k) }
}

pub(crate) unsafe fn draw_pill(mon: usize, wsn: usize, cnt: i32, act: i32, pct: i32, hpct: i32) {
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
    let base1 = if cnt > 0 { format!("{}/{}", act, cnt) } else { "0".to_string() };
    let nm = cfg.ws_names.get(mon.min(MAX_MON - 1) * NWS + wsn.wrapping_sub(1)).cloned().unwrap_or_default();
    let s1 = w(&base1);
    let sn = w(&nm);
    let s2 = w(&if pct > 0 { format!("W {}%  H {}%", pct, hpct) } else { "\u{2014}".to_string() });
    let n = cnt.min(8);
    let ad = (if cnt > 0 { act - 1 } else { -1 }).min(n - 1);

    let sdc = GetDC(null_mut());
    let dc = CreateCompatibleDC(sdc);
    let mut lf: LOGFONTW = zeroed();
    lf.lfQuality = ANTIALIASED_QUALITY as u8;
    // Windows 11 system font; falls back to Segoe UI where it is not installed
    // the font probe (2 CreateFont + GetTextFace) runs once; the result is cached
    static FACE: AtomicUsize = AtomicUsize::new(usize::MAX);
    const FACES: [&str; 3] = ["Segoe UI Variable Text", "Segoe UI Variable Display", "Segoe UI"];
    let mut fi = FACE.load(SeqCst);
    if fi >= FACES.len() {
        fi = 2;
        for (ci, cand) in FACES[..2].iter().enumerate() {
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
                fi = ci;
                break;
            }
        }
        FACE.store(fi, SeqCst);
    }
    let face = FACES[fi];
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
    let mut zn: SIZE = zeroed();
    GetTextExtentPoint32W(dc, sn.as_ptr(), sn.len() as i32 - 1, &mut zn);
    SelectObject(dc, f1);
    GetTextExtentPoint32W(dc, s1.as_ptr(), s1.len() as i32 - 1, &mut z1);
    GetTextExtentPoint32W(dc, s2.as_ptr(), s2.len() as i32 - 1, &mut z2);

    let dots_w = if n > 0 { (n - 1) as f64 * (dot_d + sp) + act_w } else { 0.0 };
    let x_badge = pad;
    // workspace name: a capsule in the badge colors next to the number
    let name_w = if nm.is_empty() { 0.0 } else { (zn.cx as f64 + 16.0 * sc).max(badge_d) };
    let x_name = x_badge + badge_d + 4.0 * sc;
    let x_dots = if nm.is_empty() { x_badge + badge_d + gap } else { x_name + name_w + gap };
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
    if !nm.is_empty() {
        blend(im, ww, hh, x_name + name_w / 2.0, cy, name_w / 2.0, badge_d / 2.0, badge_d / 2.0, cfg.accent, 1.0);
    }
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
    if !nm.is_empty() {
        TextOutW(dc, (x_name + (name_w - zn.cx as f64) / 2.0).round() as i32, (hh - tm.tmHeight) / 2, sn.as_ptr(), sn.len() as i32 - 1);
    }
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
    let bf = pill_blend();
    UpdateLayeredWindow(s.hpill, sdc, &pd, &sz, dc, &ps, 0, &bf, ULW_ALPHA);
    SetWindowPos(s.hpill, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteObject(f1);
    DeleteObject(fb);
    DeleteDC(dc);
    ReleaseDC(null_mut(), sdc);
}

pub(crate) unsafe fn update_pill() {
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
        if PILL_SHOW || PILL_A == 0.0 {
            PILL_A = 0.0;
            ShowWindow(s.hpill, SW_HIDE);
        }
        return;
    }
    draw_pill(fm, cur + 1, cnt, act, pct, hpct);
}

pub(crate) static mut PILL_A: f64 = 0.0; // fade level 0..1
pub(crate) static mut PILL_SHOW: bool = false;
pub(crate) static mut PILL_LAST: i64 = 0;

pub(crate) unsafe fn pill_blend() -> BLENDFUNCTION {
    BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (PILL_A * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 }
}
pub(crate) unsafe fn fade_to(show: bool) {
    PILL_SHOW = show;
    if !g().cfg.anim {
        PILL_A = if show { 1.0 } else { 0.0 };
    } else {
        QueryPerformanceCounter(&mut PILL_LAST);
        frames_on(F_PILL, g().hmain, T_FADE);
    }
}
pub(crate) unsafe fn fade_tick() {
    frame_done(F_PILL);
    let s = g();
    let mut now = 0i64;
    QueryPerformanceCounter(&mut now);
    let dt = ((now - PILL_LAST) as f64 / s.qf as f64).clamp(0.0, 0.05);
    PILL_LAST = now;
    PILL_A = (PILL_A + if PILL_SHOW { dt } else { -dt } / 0.18).clamp(0.0, 1.0);
    let bf = pill_blend();
    UpdateLayeredWindow(s.hpill, null_mut(), null(), null(), null_mut(), null(), 0, &bf, ULW_ALPHA);
    if PILL_A == if PILL_SHOW { 1.0 } else { 0.0 } {
        frames_off(F_PILL);
        if !PILL_SHOW {
            ShowWindow(s.hpill, SW_HIDE);
        }
    }
}

pub(crate) unsafe fn show_pill() {
    let s = g();
    if s.hpill.is_null() || !s.enabled {
        return;
    }
    s.pill_visible = true;
    s.pill_st.on = -1;
    fade_to(true);
    update_pill();
    SetTimer(s.hmain, T_PILL, s.cfg.duration, None);
}
pub(crate) unsafe fn hide_pill() {
    let s = g();
    KillTimer(s.hmain, T_PILL);
    s.pill_visible = false;
    s.pill_st.on = -1;
    if !s.hpill.is_null() {
        fade_to(false);
        if PILL_A == 0.0 {
            ShowWindow(s.hpill, SW_HIDE);
        }
    }
}
