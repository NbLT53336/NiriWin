// Layout: turns the model (monitors, workspaces, columns) into target window rectangles.
// The arithmetic lives in calc.rs; this file only reads and writes the model.
use super::*;

// ---------- layout ----------
pub(crate) unsafe fn query_min_h(h: HWND) -> f64 {
    let mut mmi: MINMAXINFO = zeroed();
    let mut res: usize = 0;
    let ok = SendMessageTimeoutW(h, WM_GETMINMAXINFO, 0, &mut mmi as *mut _ as LPARAM, SMTO_ABORTIFHUNG, 40, &mut res);
    if ok == 0 { 0.0 } else { mmi.ptMinTrackSize.y as f64 }
}

pub(crate) fn layout_one(mi: usize, k: usize) {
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
    for col in ws.cols.iter_mut() {
        if col.focus >= col.w.len() {
            col.focus = col.w.len() - 1;
        }
    }
    let fracs: Vec<f64> = ws.cols.iter().map(|c| c.frac).collect();
    let (sx, cw, total) = calc::col_widths(&fracs, avail, gap);
    let v = calc::resolve_view(calc::View { view: ws.view, free: ws.free, center: ws.center }, calways, ws.fcol, &sx, &cw, avail, total);
    (ws.view, ws.free, ws.center) = (v.view, v.free, v.center);
    let view = ws.view;
    for (c, col) in ws.cols.iter_mut().enumerate() {
        let n = col.w.len();
        let tabbed = col.tabs && n > 1;
        let hf: Vec<f64> = col.w.iter().map(|w| w.hf).collect();
        let mut hs = calc::base_heights(&hf, hh, gap, tabbed);
        if n > 1 && !tabbed {
            // respect each window's own minimum height, shrink the others so gaps stay intact
            let mut mins = vec![0.0f64; n];
            for (i, wn) in col.w.iter_mut().enumerate() {
                if wn.minh < 0.0 {
                    wn.minh = (unsafe { query_min_h(wn.h) } - (wn.it + wn.ib) as f64).max(0.0);
                }
                mins[i] = wn.minh;
            }
            calc::apply_min_heights(&mut hs, &mins, hh - (n as f64 - 1.0) * gap);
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
            if !tabbed {
                y += h + gap;
            }
        }
    }
}

pub(crate) unsafe fn layout() {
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
