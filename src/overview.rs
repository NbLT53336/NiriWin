// Overview: the zoomed-out view of all workspaces, with search, drag and drop.
use super::*;

// ---------- overview ----------
pub(crate) static mut OV_REG: bool = false;
pub(crate) static mut OV_PALE: HWND = null_mut();
pub(crate) static mut OV_PALE_IDX: usize = usize::MAX;
pub(crate) static mut OV_PALE_REG: bool = false;
// color-key: pixels of this color are fully transparent (wallpaper shows through)
pub(crate) const OV_KEY: u32 = 0x00010001;
pub(crate) const OV_TIMER: usize = 77;
pub(crate) const OV_GAP: f64 = 10.0; // gap between workspaces
pub(crate) const OV_ZOOM: f64 = 0.5; // Niri overview zoom

// window rects, unscaled: x from the left edge of the row, y from the workspace-area center (x0, y0, x1, y1, row index)
pub(crate) static mut OV_W: Vec<(f64, f64, f64, f64, usize)> = Vec::new();
pub(crate) static mut OV_NROWS: usize = 0;
pub(crate) static mut OV_GEOM: (f64, f64, f64, f64) = (0.0, 0.0, 0.0, 0.0); // wa left and center y (client coords), wa width/height
pub(crate) static mut OV_ORG: (i32, i32) = (0, 0);
pub(crate) static mut OV_Z: f64 = 1.0;
pub(crate) static mut OV_ZT: f64 = 0.5;
pub(crate) static mut OV_POS: f64 = 0.0; // current row position (float, rows)
pub(crate) static mut OV_POST: f64 = 0.0;
pub(crate) static mut OV_X: f64 = 0.0; // horizontal scroll (unscaled units), only for rows wider than the screen
pub(crate) static mut OV_D: Vec<f64> = Vec::new(); // per row: real offset of the first column, eased out while zooming
pub(crate) static mut OV_XT: f64 = 0.0;
pub(crate) static mut OV_XMAX: f64 = 0.0;
pub(crate) static mut OV_WIDE: Vec<f64> = Vec::new(); // per row: how far it can scroll, 0 = fits
pub(crate) static mut OV_CATCH: HWND = null_mut();
pub(crate) static mut OV_SEL: (usize, usize, usize) = (0, usize::MAX, 0); // (row, column, window); column MAX = empty workspace
pub(crate) static mut OV_IDX: Vec<(usize, usize, usize)> = Vec::new(); // parallel to ov_items
pub(crate) static mut OV_PALE_VIS: bool = false;
pub(crate) static mut OV_CATCH_REG: bool = false;
pub(crate) static mut OV_LAST: i64 = 0;
pub(crate) static mut OV_CLOSING: bool = false;
pub(crate) static mut OV_DEAD: Vec<bool> = Vec::new(); // windows closed from the overview
pub(crate) static mut OV_MATCH: Vec<bool> = Vec::new(); // search filter result per item
pub(crate) static mut OV_SEARCH: bool = false;
pub(crate) static mut OV_Q: String = String::new();
pub(crate) static mut OV_SKIP_CHAR: bool = false;
pub(crate) static mut OV_DRAG: Option<(usize, POINT)> = None; // (item, press point)
pub(crate) static mut OV_DRAGGING: bool = false;
pub(crate) static mut OV_V: [f64; 3] = [0.0; 3]; // velocities of zoom, row, scroll
pub(crate) static mut OV_SHIFT: Vec<(f64, f64)> = Vec::new(); // (current, wanted) gap offset per item
pub(crate) static mut OV_VERT: Vec<bool> = Vec::new(); // gap offset is vertical
pub(crate) static mut OV_DROP: usize = usize::MAX; // row under the cursor while dragging
pub(crate) static mut OV_NOZOOM: bool = false;
// what to do when the closing animation ends: (monitor, workspace, window or null)
pub(crate) static mut OV_PENDING: Option<(usize, usize, HWND)> = None;

// open the selected window / workspace
pub(crate) unsafe fn ov_enter() {
    let s = g();
    if let Some((_, m, kk)) = s.ov_rows.get(OV_SEL.0).copied() {
        let h = OV_IDX.iter().position(|&x| x == OV_SEL).map(|i| s.ov_items[i].3).unwrap_or(null_mut());
        overview_begin_close(Some((m, kk, h)));
    }
}

// close one window from the overview (its thumbnail disappears at once)
pub(crate) unsafe fn ov_kill_item(i: usize) {
    let s = g();
    if i >= s.ov_items.len() || OV_DEAD[i] {
        return;
    }
    PostMessageW(s.ov_items[i].3, WM_CLOSE, 0, 0);
    OV_DEAD[i] = true;
    if s.ov_thumbs[i] != 0 {
        DwmUnregisterThumbnail(s.ov_thumbs[i]);
        s.ov_thumbs[i] = 0;
    }
    if OV_IDX.get(i).copied() == Some(OV_SEL) {
        let before = OV_SEL;
        ov_move_h(1);
        if OV_SEL == before {
            ov_move_h(-1);
        }
        if OV_SEL == before {
            ov_move_v(1);
        }
    }
    ov_apply();
}

pub(crate) unsafe fn ov_item_at(x: i32, y: i32) -> Option<usize> {
    let s = g();
    for (i, (r, _, _, _)) in s.ov_items.iter().enumerate().rev() {
        if x >= r.left && x < r.right && y >= r.top && y < r.bottom && !OV_DEAD[i] {
            return Some(i);
        }
    }
    None
}

// search by window title: non-matching thumbnails are dimmed
pub(crate) unsafe fn ov_filter() {
    let s = g();
    let q = OV_Q.to_lowercase();
    for i in 0..s.ov_items.len() {
        let ok = if q.is_empty() {
            true
        } else {
            let mut b = [0u16; 256];
            let n = GetWindowTextW(s.ov_items[i].3, b.as_mut_ptr(), 256).max(0) as usize;
            String::from_utf16_lossy(&b[..n]).to_lowercase().contains(&q)
        };
        OV_MATCH[i] = ok;
    }
    let cur_ok = OV_IDX.iter().position(|&x| x == OV_SEL).map(|i| OV_MATCH[i] && !OV_DEAD[i]).unwrap_or(false);
    if !cur_ok {
        if let Some(i) = (0..OV_IDX.len()).find(|&i| OV_MATCH[i] && !OV_DEAD[i]) {
            ov_select(OV_IDX[i]);
        }
    }
    ov_apply();
}

pub(crate) unsafe fn ov_search_key(vk: u32) {
    match vk {
        0x1B => {
            OV_SEARCH = false;
            OV_Q.clear();
            ov_filter();
        }
        0x08 => {
            OV_Q.pop();
            ov_filter();
        }
        0x0D => ov_enter(),
        0x26 => ov_move_v(-1),
        0x28 => ov_move_v(1),
        0x25 => ov_move_h(-1),
        0x27 => ov_move_h(1),
        _ => {}
    }
    let s = g();
    if !s.ov.is_null() {
        InvalidateRect(s.ov, null(), 0);
    }
}

// columns of overview row `ri` as (column, center x), not counting the dragged item
// pixels at the current screen scale
unsafe fn ov_px(v: f64) -> f64 {
    v * GetDpiForSystem() as f64 / 96.0
}
// unscaled row width that fits on the screen when zoomed out
unsafe fn ov_visible() -> f64 {
    let s = g();
    let rc = s.mons[s.fm].rc;
    ((rc.right - rc.left) as f64 - OV_GEOM.0 - ov_px(56.0)) / OV_ZOOM
}
// 0 = real screen, 1 = fully zoomed out
unsafe fn ov_f() -> f64 {
    ((1.0 - OV_Z) / (1.0 - OV_ZOOM)).clamp(0.0, 1.0)
}
// screen x of the left edge of the rows
unsafe fn ov_left() -> f64 {
    OV_GEOM.0 + ov_px(56.0) * ov_f()
}
// row x (unscaled) -> screen x: every row is pinned to the left edge
unsafe fn ov_x(ri: usize, x: f64) -> f64 {
    let f = ov_f();
    let d = OV_D.get(ri).copied().unwrap_or(0.0);
    let scroll = OV_X.min(OV_WIDE.get(ri).copied().unwrap_or(0.0));
    ov_left() + (x + d * (1.0 - f) - scroll * f) * OV_Z
}

pub(crate) unsafe fn ov_cols(ri: usize, skip: usize) -> Vec<(usize, f64)> {
    let mut v: Vec<(usize, f64)> = Vec::new();
    for (j, &(r, c, _)) in OV_IDX.iter().enumerate() {
        if r == ri && j != skip && !v.iter().any(|x| x.0 == c) {
            let (x0, _, x1, _, _) = OV_W[j];
            v.push((c, ov_x(ri, (x0 + x1) / 2.0)));
        }
    }
    v
}

#[derive(Clone, Copy)]
pub(crate) enum OvTo {
    Col(usize),                // a new column at this position
    Stack(HWND, usize, usize), // into a stack: a window already there, its column, index in the stack
}

// where the dragged item `di` would land in row `ri` with the cursor at (x, y):
// the middle half of a column joins its stack (above, between, below), its sides and the gaps make a new column
pub(crate) unsafe fn ov_target(ri: usize, di: usize, x: f64, y: f64) -> Option<OvTo> {
    let (_, wcy, _, wah) = OV_GEOM;
    let z = OV_Z;
    let row_y = wcy + (ri as f64 - OV_POS) * (wah * z + OV_GAP);
    let span = |j: usize| (ov_x(ri, OV_W[j].0), ov_x(ri, OV_W[j].2));
    let others = |c: usize| (0..OV_IDX.len()).filter(move |&j| j != di && OV_IDX[j].0 == ri && OV_IDX[j].1 == c && !OV_DEAD.get(j).copied().unwrap_or(false));
    let cols = ov_cols(ri, di);
    for &(c, _) in cols.iter() {
        let j = match others(c).next() { Some(j) => j, None => continue };
        let (l, r) = span(j);
        let edge = (r - l) * 0.25;
        if x >= l + edge && x < r - edge && others(c).count() < g().cfg.max_stack {
            let at = others(c).filter(|&j| row_y + (OV_W[j].1 + OV_W[j].3) / 2.0 * z < y).count();
            return Some(OvTo::Stack(g().ov_items[j].3, c, at));
        }
    }
    // a lone window released over its own place stays where it is
    let (r0, c0, _) = OV_IDX[di];
    let (l, r) = span(di);
    if r0 == ri && x >= l && x < r && others(c0).next().is_none() {
        return None;
    }
    Some(OvTo::Col(cols.iter().filter(|c| c.1 < x).count()))
}

// drop a dragged window into a workspace row, then rebuild the overview
pub(crate) unsafe fn ov_drop(h: HWND, m2: usize, k2: usize, to: OvTo) {
    let s = g();
    let (m, k, c, i) = match find_all(h) {
        Some(f) => f,
        None => return,
    };
    let (frac, pf) = { let col = &s.mons[m].ws[k].cols[c]; (col.frac, col.prevfrac) };
    let mut win = s.mons[m].ws[k].cols[c].w[i];
    remove_win(m, k, c, i);
    win.hf = 0.0;
    win.fresh = true;
    if win.fs != 0 {
        set_fs(&mut win, 0);
    }
    let stack = match to {
        OvTo::Stack(anchor, _, at) => find_all(anchor).map(|f| (f.2, at)),
        OvTo::Col(_) => None,
    };
    let t = &mut s.mons[m2].ws[k2];
    match stack {
        Some((c2, at)) if c2 < t.cols.len() => {
            let col = &mut t.cols[c2];
            let at = at.min(col.w.len());
            col.w.insert(at, win);
            col.focus = at;
            t.fcol = c2;
        }
        _ => {
            let pos = match to { OvTo::Col(p) => p.min(t.cols.len()), _ => t.cols.len() };
            t.cols.insert(pos, Col { w: vec![win], focus: 0, frac, prevfrac: pf, tabs: false });
            t.fcol = pos;
        }
    }
    t.free = false;
    // rebuild without the zoom-in animation and keep the moved window selected
    OV_NOZOOM = true;
    overview_close();
    overview_open();
    OV_NOZOOM = false;
    if let Some(ii) = g().ov_items.iter().position(|x| x.3 == h) {
        ov_select(OV_IDX[ii]);
        OV_POS = OV_POST;
    }
}

// mouse button in the overview: [mouse] overview_select
pub(crate) unsafe fn ov_mouse(trig: u8) {
    if OV_CLOSING || g().ov.is_null() {
        return;
    }
    let mods = mods_now(false);
    let act = g().cfg.mouse.iter().find(|&&(mm, tt, a)| tt == trig && mm == mods && matches!(a, MA_OV_SELECT | MA_OV_KILL)).map(|x| x.2);
    match act {
        Some(MA_OV_SELECT) => ov_cursor_click(),
        Some(MA_OV_KILL) => {
            let mut p: POINT = zeroed();
            GetCursorPos(&mut p);
            if let Some(i) = ov_item_at(p.x - OV_ORG.0, p.y - OV_ORG.1) {
                ov_kill_item(i);
            }
        }
        _ => {}
    }
}

// key in the overview: [overview_binds]
pub(crate) unsafe fn ov_key(vk: u32) -> bool {
    if OV_CLOSING || g().ov.is_null() {
        return false;
    }
    let mods = mods_now(false);
    if vk == VK_ESCAPE as u32 && mods == 0 {
        overview_begin_close(None);
        return true;
    }
    let act = match g().cfg.ov_keys.iter().find(|&&(mm, k, _)| k == vk && mm == mods) {
        Some(x) => x.2,
        None => return false,
    };
    match act {
        OK_SELECT => ov_enter(),
        OK_KILL => {
            if OV_SEL.1 != usize::MAX {
                if let Some(i) = OV_IDX.iter().position(|&x| x == OV_SEL) {
                    ov_kill_item(i);
                }
            }
        }
        OK_SEARCH => {
            OV_SEARCH = true;
            OV_Q.clear();
            OV_SKIP_CHAR = true;
            ov_filter();
        }
        OK_UP => ov_move_v(-1),
        OK_DOWN => ov_move_v(1),
        OK_LEFT => ov_move_h(-1),
        OK_RIGHT => ov_move_h(1),
        _ => {}
    }
    true
}

pub(crate) unsafe fn ov_cursor_click() {
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    overview_click(p.x - OV_ORG.0, p.y - OV_ORG.1);
}

// wheel in the overview: [mouse] overview_workspace_wheel / overview_strip_wheel
pub(crate) unsafe fn ov_wheel(wp: WPARAM) {
    if OV_CLOSING || g().ov.is_null() {
        return;
    }
    let d = ((wp >> 16) & 0xffff) as u16 as i16 as f64 / 120.0;
    let n = if d >= 0.0 { d.floor().max(1.0) } else { d.ceil().min(-1.0) };
    let mods = mods_now(false);
    let act = g().cfg.mouse.iter().find(|&&(mm, tt, a)| tt == 4 && mm == mods && matches!(a, MA_OV_WS | MA_OV_STRIP)).map(|x| x.2);
    match act {
        Some(MA_OV_STRIP) => ov_hscroll(-n),
        Some(MA_OV_WS) => ov_vscroll(-n),
        _ => {}
    }
}

pub(crate) unsafe fn ov_row_sel(ri: usize) -> (usize, usize, usize) {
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
pub(crate) unsafe fn ov_select(sel: (usize, usize, usize)) {
    OV_SEL = sel;
    OV_POST = sel.0 as f64;
    let max = OV_WIDE.get(sel.0).copied().unwrap_or(0.0);
    if sel.1 != usize::MAX && max > 0.0 {
        if let Some(i) = OV_IDX.iter().position(|&x| x == sel) {
            // scroll only as far as needed to show the selected window
            let (x0, _, x1, _, _) = OV_W[i];
            OV_XT = OV_XT.min(x0).max(x1 - ov_visible()).clamp(0.0, max);
        }
    }
    ov_kick();
}

pub(crate) unsafe fn ov_move_row(dir: i32) {
    let n = g().ov_rows.len() as i32;
    let t = OV_SEL.0 as i32 + dir;
    if t >= 0 && t < n {
        ov_select(ov_row_sel(t as usize));
    }
}

pub(crate) unsafe fn ov_vscroll(rows: f64) {
    if OV_CLOSING {
        return;
    }
    let dir = if rows < 0.0 { -1 } else { 1 };
    for _ in 0..(rows.abs().round() as i32) {
        ov_move_row(dir);
    }
}

pub(crate) unsafe fn ov_move_h(dir: i32) {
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

pub(crate) unsafe fn ov_move_v(dir: i32) {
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

pub(crate) unsafe fn ov_hscroll(steps: f64) {
    let dir = if steps < 0.0 { -1 } else { 1 };
    for _ in 0..(steps.abs().round() as i32) {
        ov_move_h(dir);
    }
}

// handles wheel/click for the helper windows (pale area and the invisible catcher)
pub(crate) unsafe extern "system" fn pale_proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            ov_mouse(1);
            0
        }
        WM_RBUTTONDOWN => {
            ov_mouse(2);
            0
        }
        WM_MBUTTONDOWN => {
            ov_mouse(3);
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
pub(crate) unsafe fn ov_apply() {
    let s = g();
    if s.ov.is_null() {
        return;
    }
    let (_, wcy, waw, wah) = OV_GEOM;
    let z = OV_Z;
    let step = wah * z + OV_GAP;
    for i in 0..s.ov_rows.len() {
        let cy = wcy + (i as f64 - OV_POS) * step;
        s.ov_rows[i].0 = RECT {
            left: ov_left().round() as i32,
            top: (cy - wah * z / 2.0).round() as i32,
            right: (ov_left() + waw * z).round() as i32,
            bottom: (cy + wah * z / 2.0).round() as i32,
        };
    }
    for (i, &(x0, y0, x1, y1, ri)) in OV_W.iter().enumerate() {
        let cy = wcy + (ri as f64 - OV_POS) * step;
        let r = RECT {
            left: ov_x(ri, x0).round() as i32,
            top: (cy + y0 * z).round() as i32,
            right: ov_x(ri, x1).round() as i32,
            bottom: (cy + y1 * z).round() as i32,
        };
        let mut r = r;
        if OV_SHIFT.len() <= i {
            OV_SHIFT.resize(i + 1, (0.0, 0.0));
        }
        // open a gap where the window would land: sideways for a new column, up and down inside a stack
        let (mut want, mut vert) = (0.0, false);
        if let Some((di, _)) = OV_DRAG {
            if OV_DRAGGING && OV_DROP == ri && di != i {
                let mut p: POINT = zeroed();
                GetCursorPos(&mut p);
                let d = 24.0 * GetDpiForSystem() as f64 / 96.0;
                match ov_target(ri, di, (p.x - OV_ORG.0) as f64, (p.y - OV_ORG.1) as f64) {
                    Some(OvTo::Col(pos)) => {
                        let rank = ov_cols(ri, di).iter().filter(|c| c.0 < OV_IDX[i].1).count();
                        want = if rank < pos { -d } else { d };
                    }
                    Some(OvTo::Stack(_, c, at)) if OV_IDX[i].1 == c => {
                        let rank = (0..OV_IDX.len()).filter(|&j| j != di && OV_IDX[j].0 == ri && OV_IDX[j].1 == c && OV_IDX[j].2 < OV_IDX[i].2).count();
                        want = if rank < at { -d / 2.0 } else { d / 2.0 };
                        vert = true;
                    }
                    _ => {}
                }
            }
        }
        if OV_VERT.len() <= i {
            OV_VERT.resize(i + 1, false);
        }
        if want != 0.0 && OV_VERT[i] != vert {
            OV_VERT[i] = vert;
            OV_SHIFT[i].0 = 0.0;
        }
        OV_SHIFT[i].1 = want;
        if !s.cfg.anim_ov {
            OV_SHIFT[i].0 = want;
        }
        let d = OV_SHIFT[i].0.round() as i32;
        if OV_VERT[i] {
            r.top += d;
            r.bottom += d;
        } else {
            r.left += d;
            r.right += d;
        }
        if OV_DEAD.get(i).copied().unwrap_or(false) {
            s.ov_items[i].0 = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            continue;
        }
        let dragged = OV_DRAGGING && matches!(OV_DRAG, Some((di, _)) if di == i);
        if dragged {
            let mut p: POINT = zeroed();
            GetCursorPos(&mut p);
            let (cx, cy) = (p.x - OV_ORG.0, p.y - OV_ORG.1);
            let (rw, rh) = (r.right - r.left, r.bottom - r.top);
            r = RECT { left: cx - rw / 2, top: cy - rh / 2, right: cx - rw / 2 + rw, bottom: cy - rh / 2 + rh };
        }
        s.ov_items[i].0 = r;
        let th = s.ov_thumbs[i];
        if th != 0 {
            let mut pr: DWM_THUMBNAIL_PROPERTIES = zeroed();
            pr.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY;
            pr.rcDestination = r;
            pr.opacity = if dragged { 200 } else if OV_MATCH.get(i).copied().unwrap_or(true) { 255 } else { 60 };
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

pub(crate) unsafe fn ov_kick() {
    let s = g();
    if !s.ov.is_null() {
        QueryPerformanceCounter(&mut OV_LAST);
        if s.cfg.anim_ov {
            frames_on(F_OV, s.ov, OV_TIMER);
        } else {
            SetTimer(s.ov, OV_TIMER, 8, None);
        }
    }
}

pub(crate) unsafe fn ov_tick() {
    let s = g();
    if s.ov.is_null() {
        return;
    }
    let mut now = 0i64;
    QueryPerformanceCounter(&mut now);
    let dt = ((now - OV_LAST) as f64 / s.qf as f64).clamp(0.0005, 0.05);
    OV_LAST = now;
    let a = if s.cfg.anim_ov { 1.0 - (-dt * s.cfg.speed).exp() } else { 1.0 };
    let mut moving = false;
    if s.cfg.anim_ov {
        let w = s.cfg.speed;
        spring_to(&mut OV_Z, &mut OV_V[0], OV_ZT, dt, w, 1.0, 0.002, &mut moving);
        spring_to(&mut OV_POS, &mut OV_V[1], OV_POST, dt, w, 1.0, 0.002, &mut moving);
        spring_to(&mut OV_X, &mut OV_V[2], OV_XT, dt, w, 1.0, 0.5, &mut moving);
    } else {
        (OV_Z, OV_POS, OV_X) = (OV_ZT, OV_POST, OV_XT);
    }
    for sh in OV_SHIFT.iter_mut() {
        sh.0 += (sh.1 - sh.0) * a;
    }
    ov_apply();
    // keep frames coming while the gap follows the cursor or is still closing
    moving |= !OV_CLOSING && (OV_DRAGGING || OV_SHIFT.iter().any(|sh| (sh.1 - sh.0).abs() > 0.5));
    if !moving {
        KillTimer(s.ov, OV_TIMER);
        frames_off(F_OV);
        if OV_CLOSING {
            ov_finish();
        }
    }
}

pub(crate) unsafe fn overview_close() {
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
        frames_off(F_OV);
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
pub(crate) unsafe fn overview_begin_close(pending: Option<(usize, usize, HWND)>) {
    let s = g();
    if s.ov.is_null() || OV_CLOSING {
        return;
    }
    if !s.cfg.anim_ov {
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

pub(crate) unsafe fn ov_finish() {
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

pub(crate) unsafe fn overview_open() {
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
    let wax = (wa.left - rc.left) as f64;
    let wcy = (wa.top + wa.bottom) as f64 / 2.0 - rc.top as f64;
    let mcy = (wa.top + wa.bottom) as f64 / 2.0;
    let cur_ri = rows.iter().position(|&k| k == s.mons[m].cur).unwrap_or(0);
    OV_GEOM = (wax, wcy, waw, wah);
    OV_ORG = (rc.left, rc.top);
    OV_NROWS = rows.len();
    OV_W.clear();
    OV_IDX.clear();
    OV_DEAD.clear();
    OV_MATCH.clear();
    OV_SEARCH = false;
    OV_Q.clear();
    OV_DRAG = None;
    OV_DRAGGING = false;
    OV_DROP = usize::MAX;
    OV_V = [0.0; 3];
    OV_SHIFT.clear();
    OV_VERT.clear();
    OV_PALE_VIS = false;
    OV_PALE_IDX = usize::MAX;
    OV_CLOSING = false;
    OV_PENDING = None;
    OV_Z = if s.cfg.anim_ov && !OV_NOZOOM { 1.0 } else { OV_ZOOM };
    OV_ZT = OV_ZOOM;
    OV_POS = cur_ri as f64;
    OV_POST = OV_POS;
    OV_X = 0.0;
    OV_XT = 0.0;
    OV_XMAX = 0.0;
    OV_WIDE.clear();
    OV_D.clear();
    let outer = s.cfg.outer as f64;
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
        // horizontal extent of the row
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for col in s.mons[m].ws[k].cols.iter() {
            for win in col.w.iter() {
                lo = lo.min(win.tx);
                hi = hi.max(win.tx + win.tw);
            }
        }
        if hi <= lo {
            (lo, hi) = (wa.left as f64 + outer, wa.left as f64 + outer);
        }
        let base = outer - lo;
        let max = (hi + base + outer - ov_visible()).max(0.0);
        OV_XMAX = OV_XMAX.max(max);
        OV_WIDE.push(max);
        OV_D.push(lo - (wa.left as f64 + outer));
        for (ci, col) in s.mons[m].ws[k].cols.iter().enumerate() {
            for (wi, win) in col.w.iter().enumerate() {
                OV_IDX.push((ri, ci, wi));
                OV_W.push((win.tx + base, win.ty - mcy, win.tx + win.tw + base, win.ty + win.th - mcy, ri));
                s.ov_items.push((zeroed(), m, k, win.h));
                OV_DEAD.push(false);
                OV_MATCH.push(true);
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
    ov_select(ov_row_sel(cur_ri)); // also scrolls a wide row to the focused window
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

pub(crate) unsafe fn overview_click(x: i32, y: i32) {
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

pub(crate) unsafe fn mkbrush(c: Rgb) -> HBRUSH {
    CreateSolidBrush((c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16))
}

pub(crate) unsafe extern "system" fn ov_proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_TIMER => {
            if wp == OV_TIMER {
                frame_done(F_OV);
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
            if OV_DRAGGING && OV_DROP != usize::MAX {
                if let Some((r, _, _)) = s.ov_rows.get(OV_DROP) {
                    frame(r);
                }
            }
            // workspace number, left of the bottom-left corner of each row
            if ov_f() > 0.5 {
                let h = ov_px(32.0).round() as i32;
                // not antialiased (quality 3): smoothed edges would leave a dark fringe on the color key
                let f = CreateFontW(-h, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 3, 0, w("Segoe UI").as_ptr());
                let of = SelectObject(hdc, f);
                SetBkMode(hdc, TRANSPARENT as i32);
                for (r, _m, k) in s.ov_rows.iter() {
                    let v: Vec<u16> = (k + 1).to_string().encode_utf16().collect();
                    let right = r.left - ov_px(12.0).round() as i32;
                    // dark shadow first, so the white digit reads on any wallpaper
                    for (d, color) in [(2, 0x00101010), (0, 0x00FFFFFF)] {
                        let mut b = RECT { left: right - h + d, top: r.bottom - h * 4 / 3 + d, right: right + d, bottom: r.bottom + d };
                        SetTextColor(hdc, color);
                        DrawTextW(hdc, v.as_ptr(), v.len() as i32, &mut b, DT_RIGHT | DT_BOTTOM | DT_SINGLELINE);
                    }
                }
                SelectObject(hdc, of);
                DeleteObject(f);
            }
            if OV_SEARCH {
                let dpi = GetDpiForSystem() as i32;
                let sc = |v: i32| v * dpi / 96;
                let (bw, bh) = (sc(440), sc(44));
                let bx = (cr.right - bw) / 2;
                let br = RECT { left: bx, top: sc(28), right: bx + bw, bottom: sc(28) + bh };
                let dark = CreateSolidBrush(0x00302828);
                FillRect(hdc, &br, dark);
                DeleteObject(dark);
                for i in 0..2 {
                    let e = RECT { left: br.left - i, top: br.top - i, right: br.right + i, bottom: br.bottom + i };
                    FrameRect(hdc, &e, acc);
                }
                let f = CreateFontW(-sc(18), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w("Segoe UI").as_ptr());
                let of = SelectObject(hdc, f);
                SetBkMode(hdc, TRANSPARENT as i32);
                let (txt, col) = if OV_Q.is_empty() {
                    (if LANG_RU { "Введите для поиска окон…" } else { "Type to search windows…" }.to_string(), 0x00A0A0A0)
                } else {
                    (format!("{}|", OV_Q), 0x00FFFFFF)
                };
                SetTextColor(hdc, col);
                let v: Vec<u16> = txt.encode_utf16().collect();
                let mut tr = RECT { left: br.left + sc(14), top: br.top, right: br.right - sc(14), bottom: br.bottom };
                DrawTextW(hdc, v.as_ptr(), v.len() as i32, &mut tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                SelectObject(hdc, of);
                DeleteObject(f);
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
            let mods = mods_now(false);
            let sel = g().cfg.mouse.iter().any(|&(mm, tt, a)| tt == 1 && mm == mods && a == MA_OV_SELECT);
            if sel && !OV_CLOSING {
                let mut p: POINT = zeroed();
                GetCursorPos(&mut p);
                let (x, y) = (p.x - OV_ORG.0, p.y - OV_ORG.1);
                if let Some(i) = ov_item_at(x, y) {
                    // a click opens the window, a drag moves it between windows or to another workspace
                    OV_DRAG = Some((i, POINT { x, y }));
                    OV_DRAGGING = false;
                    SetCapture(hw);
                    return 0;
                }
            }
            ov_mouse(1);
            0
        }
        WM_MOUSEMOVE => {
            if let Some((_, p0)) = OV_DRAG {
                let mut p: POINT = zeroed();
                GetCursorPos(&mut p);
                let (x, y) = (p.x - OV_ORG.0, p.y - OV_ORG.1);
                if !OV_DRAGGING && (x - p0.x).pow(2) + (y - p0.y).pow(2) > 64 {
                    OV_DRAGGING = true;
                    ov_kick();
                }
                if OV_DRAGGING {
                    let s = g();
                    OV_DROP = s.ov_rows.iter().position(|(r, _, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).unwrap_or(usize::MAX);
                    ov_apply();
                }
            }
            0
        }
        WM_LBUTTONUP => {
            if let Some((i, _)) = OV_DRAG.take() {
                ReleaseCapture();
                let dragging = OV_DRAGGING;
                let drop = OV_DROP;
                OV_DRAGGING = false;
                OV_DROP = usize::MAX;
                let s = g();
                if dragging {
                    if drop != usize::MAX && i < s.ov_items.len() {
                        let h = s.ov_items[i].3;
                        let (_, m2, k2) = s.ov_rows[drop];
                        let mut p: POINT = zeroed();
                        GetCursorPos(&mut p);
                        if let Some(to) = ov_target(drop, i, (p.x - OV_ORG.0) as f64, (p.y - OV_ORG.1) as f64) {
                            ov_drop(h, m2, k2, to);
                        }
                    }
                    ov_apply();
                } else {
                    ov_cursor_click();
                }
            }
            0
        }
        WM_CAPTURECHANGED => {
            if OV_DRAG.is_some() {
                OV_DRAG = None;
                OV_DRAGGING = false;
                OV_DROP = usize::MAX;
            }
            0
        }
        WM_RBUTTONDOWN => {
            ov_mouse(2);
            0
        }
        WM_MBUTTONDOWN => {
            ov_mouse(3);
            0
        }
        WM_CHAR => {
            if OV_SEARCH {
                if OV_SKIP_CHAR {
                    OV_SKIP_CHAR = false;
                } else if let Some(ch) = char::from_u32(wp as u32) {
                    if !ch.is_control() {
                        OV_Q.push(ch);
                        ov_filter();
                        InvalidateRect(hw, null(), 0);
                    }
                }
            }
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if OV_SEARCH {
                OV_SKIP_CHAR = false;
                ov_search_key(wp as u32);
                0
            } else if ov_key(wp as u32) {
                0
            } else {
                DefWindowProcW(hw, msg, wp, lp)
            }
        }
        WM_SYSKEYUP | WM_SYSCHAR => 0,
        WM_ACTIVATE => {
            if (wp & 0xffff) == 0 && g().ov == hw {
                overview_close();
            }
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}
