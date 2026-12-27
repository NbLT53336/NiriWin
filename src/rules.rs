// Per-program rules: one parser shared by the tiler and the settings window.
// ini:  [rules]   chrome.exe=2, 50%, monitor:1, height:50%, no_border
use super::*;

#[derive(Clone, Default, Debug)]
pub(crate) struct Rule {
    pub exe: String, // normalized: lower case, always with an extension
    pub ws: usize,   // 1..=NWS, 0 = current workspace
    pub mon: usize,  // 1..=16, 0 = monitor the window is on
    pub width: f64,  // 0.1..=1.0, 0 = default width
    pub height: f64, // 0.1..=1.0, 0 = default height
    pub nob: bool,   // no border
}

// "Chrome" -> "chrome.exe", " code.exe " -> "code.exe"
pub(crate) fn norm_exe(s: &str) -> String {
    let s = s.trim().trim_matches('"').trim().to_ascii_lowercase();
    if s.is_empty() || s.contains('.') { s } else { format!("{s}.exe") }
}

fn pct(x: &str) -> Option<f64> {
    let p = x.trim().trim_end_matches('%').trim().parse::<f64>().ok()? / 100.0;
    if (0.1..=1.0).contains(&p) { Some(p) } else { None }
}

// returns the rule and the list of tokens that were not understood
pub(crate) fn parse(key: &str, val: &str) -> (Rule, Vec<String>) {
    let mut r = Rule { exe: norm_exe(key), ..Default::default() };
    let mut bad = Vec::new();
    for tok in val.split(',') {
        let t = tok.trim().to_ascii_lowercase();
        if t.is_empty() {
            continue;
        }
        let ok = if let Ok(n) = t.parse::<usize>() {
            if (1..=NWS).contains(&n) { r.ws = n; true } else { false }
        } else if let Some(x) = t.strip_prefix("monitor:") {
            match x.trim().parse::<usize>() {
                Ok(n) if (1..=16).contains(&n) => { r.mon = n; true }
                _ => false,
            }
        } else if let Some(x) = t.strip_prefix("height:") {
            match pct(x) { Some(p) => { r.height = p; true } None => false }
        } else if t == "no_border" {
            r.nob = true;
            true
        } else if t.ends_with('%') {
            match pct(&t) { Some(p) => { r.width = p; true } None => false }
        } else {
            false
        };
        if !ok {
            bad.push(tok.trim().to_string());
        }
    }
    (r, bad)
}

// all key=value lines of an ini section (buffer grows until the section fits)
pub(crate) unsafe fn read_section(sec: &str, ini: &[u16]) -> Vec<(String, String)> {
    let mut cap = 8192usize;
    let buf = loop {
        let mut b = vec![0u16; cap];
        let n = GetPrivateProfileSectionW(w(sec).as_ptr(), b.as_mut_ptr(), cap as u32, ini.as_ptr()) as usize;
        if n + 2 < cap || cap >= (1 << 20) {
            b.truncate(n.min(cap));
            break b;
        }
        cap *= 4;
    };
    buf.split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .filter_map(|s| {
            let line = String::from_utf16_lossy(s);
            let line = line.trim();
            if line.starts_with(';') || line.starts_with('#') {
                return None;
            }
            let (k, v) = line.split_once('=')?;
            let k = k.trim();
            if k.is_empty() { None } else { Some((k.to_string(), v.trim().to_string())) }
        })
        .collect()
}

// first rule for a program wins; invalid tokens are skipped and logged
pub(crate) unsafe fn load(ini: &[u16]) -> Vec<Rule> {
    let mut out: Vec<Rule> = Vec::new();
    for (k, v) in read_section("rules", ini) {
        let (r, bad) = parse(&k, &v);
        if !bad.is_empty() {
            log_line(&format!("rules: {k}: ignored: {}", bad.join(", ")));
        }
        if r.exe.is_empty() || out.iter().any(|x| x.exe == r.exe) {
            continue;
        }
        out.push(r);
    }
    out
}

pub(crate) fn find<'a>(rules: &'a [Rule], exe: &str) -> Option<&'a Rule> {
    if exe.is_empty() {
        return None;
    }
    let e = norm_exe(exe);
    rules.iter().find(|r| r.exe == e)
}

// Applies the rules to windows that are already tiled. Windows that already sit where
// the rule wants them keep their place and only get the size / border settings.
// Returns the number of windows a rule matched.
pub(crate) unsafe fn apply_now() -> usize {
    let s = g();
    if !s.enabled || s.cfg.rules.is_empty() {
        return 0;
    }
    let mut hs: Vec<HWND> = Vec::new();
    for m in s.mons.iter() {
        for ws in m.ws.iter() {
            for c in ws.cols.iter() {
                for w in c.w.iter() {
                    hs.push(w.h);
                }
            }
        }
    }
    let nm = s.mons.len();
    let mut n = 0;
    for h in hs {
        let rule = match rule_for(h) { Some(r) => r, None => continue };
        let (m, k, c, i) = match find_all(h) { Some(p) => p, None => continue };
        let tm = if rule.mon >= 1 && rule.mon <= nm { rule.mon - 1 } else { m };
        let tk = if rule.ws > 0 { rule.ws - 1 } else { k };
        let st = g();
        if tm != m || tk != k {
            let col = &st.mons[m].ws[k].cols[c];
            let frac = if rule.width > 0.0 { rule.width } else { col.frac };
            let hf = if rule.height > 0.0 { rule.height } else { 0.0 };
            let nob = rule.nob || col.w[i].nob;
            remove_win(m, k, c, i);
            add_win(h, tm, tk, true, frac, hf, nob);
        } else {
            let col = &mut st.mons[m].ws[k].cols[c];
            if rule.width > 0.0 {
                col.frac = rule.width;
                col.prevfrac = rule.width;
            }
            if rule.height > 0.0 {
                col.w[i].hf = rule.height;
            }
            if rule.nob {
                col.w[i].nob = true;
            }
        }
        n += 1;
    }
    layout();
    n
}
