// Undo of window moves and the layout that survives a restart.
use super::*;

#[derive(Clone, PartialEq)]
struct Place {
    h: HWND,
    m: usize,
    k: usize,
    c: usize,
    i: usize,
    frac: f64,
    hf: f64,
}

static mut UNDO: Vec<Vec<Place>> = Vec::new();
static mut SAVED: String = String::new();
static mut FROZEN: bool = false;

unsafe fn snapshot() -> Vec<Place> {
    let mut v = Vec::new();
    for (m, mon) in g().mons.iter().enumerate() {
        for (k, ws) in mon.ws.iter().enumerate() {
            for (c, col) in ws.cols.iter().enumerate() {
                for (i, w) in col.w.iter().enumerate() {
                    v.push(Place { h: w.h, m, k, c, i, frac: col.frac, hf: w.hf });
                }
            }
        }
    }
    v
}

// call before anything that moves a window
pub(crate) unsafe fn push() {
    let undo = &mut *std::ptr::addr_of_mut!(UNDO);
    let s = snapshot();
    if undo.last() != Some(&s) {
        undo.push(s);
        if undo.len() > 30 {
            undo.remove(0);
        }
    }
}

// puts the listed windows back; windows that are not listed keep their columns
unsafe fn apply(mut places: Vec<Place>) {
    places.sort_by_key(|p| (p.m, p.k, p.c, p.i));
    let mut taken = Vec::new();
    for p in places {
        if p.m >= g().mons.len() || p.k >= NWS {
            continue;
        }
        if let Some((m, k, c, i)) = find_all(p.h) {
            let win = g().mons[m].ws[k].cols[c].w[i];
            let tabs = g().mons[m].ws[k].cols[c].tabs;
            remove_win(m, k, c, i);
            taken.push((p, k, win, tabs));
        }
    }
    let mut last: Option<(usize, usize, usize, usize)> = None; // m, k, saved column, column now
    for (p, old_k, mut win, tabs) in taken {
        win.hf = p.hf;
        win.applied = false;
        win.fresh = old_k != p.k;
        let ws = &mut g().mons[p.m].ws[p.k];
        ws.free = false;
        match last {
            Some((m, k, c, at)) if (m, k, c) == (p.m, p.k, p.c) => ws.cols[at].w.push(win),
            _ => {
                let at = p.c.min(ws.cols.len());
                ws.cols.insert(at, Col { w: vec![win], focus: 0, frac: p.frac, prevfrac: p.frac, tabs });
                last = Some((p.m, p.k, p.c, at));
            }
        }
    }
    layout();
}

pub(crate) unsafe fn undo() {
    let undo = &mut *std::ptr::addr_of_mut!(UNDO);
    let now = snapshot();
    while let Some(s) = undo.pop() {
        if s != now {
            apply(s);
            focus_current();
            return;
        }
    }
}

// ---------- layout across restarts ----------
unsafe fn enabled() -> bool {
    gp_int("general", "remember_layout", 0, &g().ini) != 0
}

unsafe fn file() -> String {
    let ini = from_w(&g().ini);
    format!("{}.layout", ini.strip_suffix(".ini").unwrap_or(&ini))
}

unsafe fn title(h: HWND) -> String {
    let mut b = [0u16; 256];
    GetWindowTextW(h, b.as_mut_ptr(), 256);
    from_w(&b).replace(['\t', '\n', '\r'], " ")
}

// Windows is shutting down: the windows close one by one, keep the full layout
pub(crate) unsafe fn freeze(on: bool) {
    FROZEN = on;
}

pub(crate) unsafe fn save() {
    if FROZEN || !g().enabled || !enabled() {
        return;
    }
    let mut out = String::new();
    for p in snapshot() {
        out.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", p.h as usize, g().mons[p.m].id, p.k, p.c, p.i, p.frac, p.hf, exe_name(p.h), title(p.h)));
    }
    let saved = &mut *std::ptr::addr_of_mut!(SAVED);
    if !out.is_empty() && *saved != out && std::fs::write(file(), &out).is_ok() {
        *saved = out;
    }
}

pub(crate) unsafe fn load() {
    if !enabled() {
        return;
    }
    let text = std::fs::read_to_string(file()).unwrap_or_default();
    let mut live: Vec<(HWND, String, String)> = snapshot().iter().map(|p| (p.h, exe_name(p.h), title(p.h))).collect();
    let lines: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect::<Vec<_>>()).filter(|f| f.len() == 9).collect();
    let mut found: Vec<Option<HWND>> = vec![None; lines.len()];
    // the same window first, then the same program and title, then just the program
    for pass in 0..3 {
        for (n, f) in lines.iter().enumerate() {
            if found[n].is_some() {
                continue;
            }
            let hit = live.iter().position(|w| {
                w.1 == f[7] && match pass { 0 => f[0].parse() == Ok(w.0 as usize), 1 => w.2 == f[8], _ => true }
            });
            if let Some(x) = hit {
                found[n] = Some(live.remove(x).0);
            }
        }
    }
    let places = lines.iter().zip(found).filter_map(|(f, h)| {
        Some(Place {
            h: h?,
            m: g().mons.iter().position(|m| m.id == f[1]).unwrap_or(0),
            k: f[2].parse().ok()?,
            c: f[3].parse().ok()?,
            i: f[4].parse().ok()?,
            frac: f[5].parse().ok()?,
            hf: f[6].parse().ok()?,
        })
    }).collect();
    apply(places);
}
