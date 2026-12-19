// Pure layout and animation math: no Windows types, unit-tested.
// Everything here used to be inline in layout_one(), col_geom(), step() and ov_tick().

pub(crate) const MIN_COL_W: f64 = 120.0;
pub(crate) const MIN_WIN_H: f64 = 80.0;

/// Column x-offsets and widths for column fractions `fracs`.
/// Returns (offsets, widths, total width).
pub(crate) fn col_widths(fracs: &[f64], avail: f64, gap: f64) -> (Vec<f64>, Vec<f64>, f64) {
    let (mut sx, mut cw, mut pos) = (Vec::with_capacity(fracs.len()), Vec::with_capacity(fracs.len()), 0.0);
    for f in fracs {
        let wd = (f * (avail + gap) - gap).max(MIN_COL_W);
        sx.push(pos);
        cw.push(wd);
        pos += wd + gap;
    }
    (sx, cw, pos - gap)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    pub view: f64,    // scroll offset of the strip
    pub free: bool,   // the user scrolled by hand: do not snap to the focused column
    pub center: bool, // one-shot request to center the focused column
}

/// New scroll offset after focusing column `f`. `sx`/`cw` come from `col_widths`.
pub(crate) fn resolve_view(v: View, center_always: bool, f: usize, sx: &[f64], cw: &[f64], avail: f64, total: f64) -> View {
    let View { mut view, mut free, mut center } = v;
    if center_always && !free {
        center = true;
    }
    if center {
        view = sx[f] + cw[f] / 2.0 - avail / 2.0;
        free = true;
        center = false;
    } else if !free {
        if cw[f] >= avail || sx[f] < view {
            view = sx[f];
        } else if sx[f] + cw[f] > view + avail {
            view = sx[f] + cw[f] - avail;
        }
    }
    if free {
        let last = cw.len() - 1;
        let lo = ((cw[0] - avail) / 2.0).min(0.0);
        let hi = (total - avail).max(sx[last] + (cw[last] - avail) / 2.0).max(lo);
        view = view.clamp(lo, hi);
    } else {
        if total <= avail {
            view = 0.0;
        } else if view > total - avail {
            view = total - avail;
        }
        if view < 0.0 {
            view = 0.0;
        }
    }
    View { view, free, center }
}

/// Window heights in one column before per-window minimums are applied.
/// `hf` = wanted height fraction per window (<= 0: automatic), `hh` = column height.
pub(crate) fn base_heights(hf: &[f64], hh: f64, gap: f64, tabbed: bool) -> Vec<f64> {
    let n = hf.len();
    let tot = hh - (n as f64 - 1.0) * gap;
    let mut hs = vec![0.0f64; n];
    if n == 1 || tabbed {
        hs.fill(hh);
        return hs;
    }
    let (mut fixed, mut autos) = (0.0, 0usize);
    for (i, f) in hf.iter().enumerate() {
        if *f > 0.0 {
            hs[i] = (f * (hh + gap) - gap).max(MIN_WIN_H);
            fixed += hs[i];
        } else {
            autos += 1;
        }
    }
    if autos > 0 {
        let each = ((tot - fixed) / autos as f64).max(MIN_WIN_H);
        for (i, f) in hf.iter().enumerate() {
            if *f <= 0.0 {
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
    hs
}

/// Raise heights to each window's own minimum, then take the excess back from the
/// windows that have room to spare so the column still fits (`tot` = space without gaps).
pub(crate) fn apply_min_heights(hs: &mut [f64], mins: &[f64], tot: f64) {
    let n = hs.len();
    for i in 0..n {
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

/// Damped spring: z = 1 is smooth without overshoot, z < 1 bounces.
pub(crate) fn spring_to(c: &mut f64, v: &mut f64, t: f64, dt: f64, w: f64, z: f64, eps: f64, moving: &mut bool) {
    let w = w.min(60.0);
    let n = ((dt * w * 8.0).ceil() as i32).clamp(1, 32);
    let h = dt / n as f64;
    for _ in 0..n {
        let acc = w * w * (t - *c) - 2.0 * z * w * *v;
        *v += acc * h;
        *c += *v * h;
    }
    if (t - *c).abs() < eps && v.abs() < eps * 16.0 {
        *c = t;
        *v = 0.0;
    } else {
        *moving = true;
    }
}

/// Exponential ease toward `t`; snaps when closer than half a pixel.
pub(crate) fn ease(c: &mut f64, t: f64, a: f64, moving: &mut bool) {
    *c += (t - *c) * a;
    if (t - *c).abs() < 0.5 {
        *c = t;
    } else {
        *moving = true;
    }
}

/// Monitor name ("DELL U2723QE") from a raw EDID block, or "" when it has none.
/// The name sits in one of the four 18-byte descriptors starting at byte 54 (tag 0xFC).
pub(crate) fn edid_name(edid: &[u8]) -> String {
    for d in edid.get(54..126).unwrap_or(&[]).chunks_exact(18) {
        if d[..4] == [0, 0, 0, 0xFC] {
            let raw: Vec<u8> = d[5..18].iter().copied().take_while(|&b| b != 0x0A).collect();
            let s: String = raw.iter().map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { ' ' }).collect();
            return s.trim().to_string();
        }
    }
    String::new()
}

/// One step of a smooth alpha fade (0..255). Frame-rate independent exponential ease;
/// snaps to the target when closer than 1. `animate == false` jumps straight there.
pub(crate) fn fade_step(cur: f64, tgt: f64, dt: f64, animate: bool) -> f64 {
    if !animate {
        return tgt;
    }
    let next = cur + (tgt - cur) * (1.0 - (-dt.max(0.0) * 16.0).exp());
    if (tgt - next).abs() < 1.0 { tgt } else { next }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edid_with(desc: &[u8]) -> Vec<u8> {
        let mut e = vec![0u8; 128];
        e[54 + 18..54 + 18 + desc.len()].copy_from_slice(desc); // second descriptor slot
        e
    }

    #[test]
    fn edid_name_is_read() {
        let mut d = vec![0, 0, 0, 0xFC, 0];
        d.extend_from_slice(b"DELL U2723QE\n");
        assert_eq!(edid_name(&edid_with(&d)), "DELL U2723QE");
    }

    #[test]
    fn edid_name_is_trimmed_and_padded_names_work() {
        let mut d = vec![0, 0, 0, 0xFC, 0];
        d.extend_from_slice(b"LG ULTRAGEAR\n ");
        assert_eq!(edid_name(&edid_with(&d)), "LG ULTRAGEAR");
        let mut d = vec![0, 0, 0, 0xFC, 0];
        d.extend_from_slice(b"VG27AQ      "); // 13 bytes, no terminator
        assert_eq!(edid_name(&edid_with(&d)), "VG27AQ");
    }

    #[test]
    fn edid_without_name_or_too_short() {
        assert_eq!(edid_name(&vec![0u8; 128]), "");
        assert_eq!(edid_name(&[]), "");
        assert_eq!(edid_name(&[1, 2, 3]), "");
    }

    #[test]
    fn edid_unprintable_bytes_do_not_break_it() {
        let mut d = vec![0, 0, 0, 0xFC, 0];
        d.extend_from_slice(&[b'A', 0xFF, b'B', 0x0A]);
        assert_eq!(edid_name(&edid_with(&d)), "A B");
    }

    #[test]
    fn fade_converges_without_overshoot() {
        let (mut c, tgt) = (255.0, 40.0);
        let mut prev = c;
        for _ in 0..120 {
            c = fade_step(c, tgt, 1.0 / 60.0, true);
            assert!(c <= prev && c >= tgt, "monotonic, never below the target");
            prev = c;
        }
        assert_eq!(c, tgt);
    }

    #[test]
    fn fade_takes_a_fraction_of_a_second() {
        // after 0.25 s it is ~98 % of the way there, after 0.05 s it has clearly started
        let (mut c, mut t) = (255.0f64, 0.0);
        let mut at_50ms = 0.0;
        for _ in 0..15 {
            c = fade_step(c, 100.0, 1.0 / 60.0, true);
            t += 1.0 / 60.0;
            if t >= 0.049 && at_50ms == 0.0 { at_50ms = c; }
        }
        assert!(at_50ms < 200.0 && at_50ms > 150.0); // ~55 % done after 50 ms
        assert!((c - 100.0).abs() < 0.03 * 155.0);
    }

    #[test]
    fn fade_is_frame_rate_independent() {
        let (mut a, mut b) = (255.0, 255.0);
        for _ in 0..30 { a = fade_step(a, 80.0, 1.0 / 30.0, true); }
        for _ in 0..60 { b = fade_step(b, 80.0, 1.0 / 60.0, true); }
        assert!((a - b).abs() < 1.5);
    }

    #[test]
    fn fade_off_jumps_and_bad_dt_is_safe() {
        assert_eq!(fade_step(255.0, 10.0, 0.016, false), 10.0);
        assert_eq!(fade_step(200.0, 100.0, -1.0, true), 200.0); // negative dt does not move backwards
        assert_eq!(fade_step(100.0, 100.0, 0.016, true), 100.0);
    }

    // tiny deterministic generator so the tests need no crates
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f64) / (1u64 << 31) as f64
        }
        fn range(&mut self, a: f64, b: f64) -> f64 {
            a + (b - a) * self.next()
        }
    }

    // ---- reference copies of the original inline code (verbatim logic) ----
    fn old_view(mut view: f64, mut free: bool, mut center: bool, calways: bool, f: usize, sx: &[f64], cw: &[f64], avail: f64, total: f64, ncols: usize) -> (f64, bool, bool) {
        if calways && !free {
            center = true;
        }
        if center {
            view = sx[f] + cw[f] / 2.0 - avail / 2.0;
            free = true;
            center = false;
        } else if !free {
            if cw[f] >= avail || sx[f] < view {
                view = sx[f];
            } else if sx[f] + cw[f] > view + avail {
                view = sx[f] + cw[f] - avail;
            }
        }
        if free {
            let last = ncols - 1;
            let lo = ((cw[0] - avail) / 2.0).min(0.0);
            let hi = (total - avail).max(sx[last] + (cw[last] - avail) / 2.0).max(lo);
            view = view.clamp(lo, hi);
        } else {
            if total <= avail {
                view = 0.0;
            } else if view > total - avail {
                view = total - avail;
            }
            if view < 0.0 {
                view = 0.0;
            }
        }
        (view, free, center)
    }

    fn old_heights(hf: &[f64], hh: f64, gap: f64, tabbed: bool) -> Vec<f64> {
        let n = hf.len();
        let tot = hh - (n as f64 - 1.0) * gap;
        let mut hs = vec![0.0f64; n];
        if n == 1 || tabbed {
            for v in hs.iter_mut() {
                *v = hh;
            }
        } else {
            let (mut fixed, mut autos) = (0.0, 0usize);
            for (i, f) in hf.iter().enumerate() {
                if *f > 0.0 {
                    hs[i] = (f * (hh + gap) - gap).max(80.0);
                    fixed += hs[i];
                } else {
                    autos += 1;
                }
            }
            if autos > 0 {
                let each = ((tot - fixed) / autos as f64).max(80.0);
                for (i, f) in hf.iter().enumerate() {
                    if *f <= 0.0 {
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
        hs
    }

    fn old_mins(hs: &mut [f64], mins: &[f64], tot: f64) {
        let n = hs.len();
        for i in 0..n {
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

    #[test]
    fn widths_basic() {
        // two half-width columns on 1000px with a 10px gap fill the strip exactly
        let (sx, cw, total) = col_widths(&[0.5, 0.5], 1000.0, 10.0);
        assert_eq!(cw, vec![495.0, 495.0]);
        assert_eq!(sx, vec![0.0, 505.0]);
        assert_eq!(total, 1000.0);
    }

    #[test]
    fn widths_have_a_minimum() {
        let (_, cw, _) = col_widths(&[0.01], 1000.0, 10.0);
        assert_eq!(cw[0], MIN_COL_W);
    }

    #[test]
    fn widths_empty() {
        let (sx, cw, total) = col_widths(&[], 1000.0, 10.0);
        assert!(sx.is_empty() && cw.is_empty());
        assert_eq!(total, -10.0); // callers never lay out an empty workspace
    }

    #[test]
    fn view_follows_focus() {
        let (sx, cw, total) = col_widths(&[0.5; 4], 1000.0, 10.0);
        let v = View { view: 0.0, free: false, center: false };
        // focusing the last column scrolls just enough to show it
        let r = resolve_view(v, false, 3, &sx, &cw, 1000.0, total);
        assert!((r.view - (sx[3] + cw[3] - 1000.0)).abs() < 1e-9);
        assert!(!r.free);
        // focusing the first one scrolls back
        let r = resolve_view(r, false, 0, &sx, &cw, 1000.0, total);
        assert_eq!(r.view, 0.0);
    }

    #[test]
    fn view_centers_once_then_is_free() {
        let (sx, cw, total) = col_widths(&[0.5; 5], 1000.0, 10.0);
        let v = View { view: 0.0, free: false, center: true };
        let r = resolve_view(v, false, 2, &sx, &cw, 1000.0, total);
        assert!(r.free && !r.center);
        let want = sx[2] + cw[2] / 2.0 - 500.0;
        assert!((r.view - want).abs() < 1e-9);
    }

    #[test]
    fn view_center_always() {
        let (sx, cw, total) = col_widths(&[0.33; 6], 1200.0, 8.0);
        let r = resolve_view(View { view: 0.0, free: false, center: false }, true, 3, &sx, &cw, 1200.0, total);
        assert!(r.free);
    }

    #[test]
    fn view_never_leaves_the_strip() {
        let (sx, cw, total) = col_widths(&[0.4, 0.4], 1000.0, 10.0);
        let r = resolve_view(View { view: 5000.0, free: false, center: false }, false, 1, &sx, &cw, 1000.0, total);
        assert!(r.view >= 0.0 && r.view <= (total - 1000.0).max(0.0));
        let r = resolve_view(View { view: -300.0, free: false, center: false }, false, 0, &sx, &cw, 1000.0, total);
        assert_eq!(r.view, 0.0);
    }

    #[test]
    fn heights_single_and_tabbed_fill_the_column() {
        assert_eq!(base_heights(&[0.0], 900.0, 10.0, false), vec![900.0]);
        assert_eq!(base_heights(&[0.0, 0.0, 0.0], 900.0, 10.0, true), vec![900.0; 3]);
    }

    #[test]
    fn heights_auto_split_equally() {
        let hs = base_heights(&[0.0, 0.0], 910.0, 10.0, false);
        assert_eq!(hs, vec![450.0, 450.0]);
    }

    #[test]
    fn heights_fixed_fraction_and_auto() {
        // one window wants half, the other takes the rest
        let hs = base_heights(&[0.5, 0.0], 910.0, 10.0, false);
        assert!((hs[0] - (0.5 * 920.0 - 10.0)).abs() < 1e-9);
        assert!((hs.iter().sum::<f64>() - 900.0).abs() < 1.0);
    }

    #[test]
    fn heights_overfull_are_scaled_down() {
        let hs = base_heights(&[0.8, 0.8], 910.0, 10.0, false);
        assert!((hs.iter().sum::<f64>() - 900.0).abs() < 1e-6);
    }

    #[test]
    fn mins_are_respected_and_column_still_fits() {
        let mut hs = vec![300.0, 300.0, 300.0];
        apply_min_heights(&mut hs, &[500.0, 0.0, 0.0], 900.0);
        assert!(hs[0] >= 500.0 - 1e-9);
        assert!((hs.iter().sum::<f64>() - 900.0).abs() < 1e-6);
        assert!(hs[1] < 300.0 && hs[2] < 300.0);
    }

    #[test]
    fn mins_that_cannot_fit_keep_their_size() {
        let mut hs = vec![100.0, 100.0];
        apply_min_heights(&mut hs, &[700.0, 700.0], 400.0);
        assert_eq!(hs, vec![700.0, 700.0]); // overflows rather than shrinking below the minimum
    }

    #[test]
    fn spring_settles_on_target() {
        let (mut c, mut v, mut moving) = (0.0, 0.0, false);
        for _ in 0..600 {
            moving = false;
            spring_to(&mut c, &mut v, 100.0, 1.0 / 60.0, 20.0, 1.0, 0.5, &mut moving);
            if !moving {
                break;
            }
        }
        assert!(!moving);
        assert_eq!((c, v), (100.0, 0.0));
    }

    #[test]
    fn critically_damped_spring_does_not_overshoot() {
        let (mut c, mut v, mut m) = (0.0, 0.0, false);
        let mut max = 0.0f64;
        for _ in 0..600 {
            spring_to(&mut c, &mut v, 100.0, 1.0 / 60.0, 20.0, 1.0, 0.5, &mut m);
            max = max.max(c);
        }
        assert!(max <= 100.0 + 1e-6);
    }

    #[test]
    fn underdamped_spring_overshoots() {
        let (mut c, mut v, mut m) = (0.0, 0.0, false);
        let mut max = 0.0f64;
        for _ in 0..600 {
            spring_to(&mut c, &mut v, 100.0, 1.0 / 60.0, 20.0, 0.72, 0.5, &mut m);
            max = max.max(c);
        }
        assert!(max > 100.0);
    }

    #[test]
    fn spring_stiffness_is_capped() {
        // w is clamped to 60, so a huge value must stay stable
        let (mut c, mut v, mut m) = (0.0, 0.0, false);
        for _ in 0..200 {
            spring_to(&mut c, &mut v, 50.0, 0.05, 1.0e6, 1.0, 0.5, &mut m);
            assert!(c.is_finite() && v.is_finite());
        }
    }

    #[test]
    fn ease_snaps_close_to_target() {
        let (mut c, mut m) = (99.7, false);
        ease(&mut c, 100.0, 0.1, &mut m);
        assert_eq!(c, 100.0);
        assert!(!m);
        let (mut c, mut m) = (0.0, false);
        ease(&mut c, 100.0, 0.5, &mut m);
        assert_eq!(c, 50.0);
        assert!(m);
    }

    // ---- the refactored math must equal the original code on random input ----
    #[test]
    fn matches_original_view_logic() {
        let mut r = Rng(1);
        for _ in 0..20000 {
            let n = 1 + (r.range(0.0, 8.0) as usize);
            let fr: Vec<f64> = (0..n).map(|_| r.range(0.05, 1.0)).collect();
            let avail = r.range(300.0, 3000.0);
            let gap = r.range(0.0, 30.0);
            let (sx, cw, total) = col_widths(&fr, avail, gap);
            let f = (r.range(0.0, n as f64) as usize).min(n - 1);
            let view = r.range(-500.0, 4000.0);
            let (free, center, calways) = (r.next() < 0.4, r.next() < 0.2, r.next() < 0.3);
            let new = resolve_view(View { view, free, center }, calways, f, &sx, &cw, avail, total);
            let old = old_view(view, free, center, calways, f, &sx, &cw, avail, total, n);
            assert_eq!((new.view, new.free, new.center), old);
        }
    }

    #[test]
    fn matches_original_height_logic() {
        let mut r = Rng(7);
        for _ in 0..20000 {
            let n = 1 + (r.range(0.0, 6.0) as usize);
            let hf: Vec<f64> = (0..n).map(|_| if r.next() < 0.5 { 0.0 } else { r.range(0.1, 1.0) }).collect();
            let (hh, gap, tabbed) = (r.range(200.0, 2000.0), r.range(0.0, 30.0), r.next() < 0.2);
            assert_eq!(base_heights(&hf, hh, gap, tabbed), old_heights(&hf, hh, gap, tabbed));
            if n > 1 && !tabbed {
                let tot = hh - (n as f64 - 1.0) * gap;
                let mins: Vec<f64> = (0..n).map(|_| if r.next() < 0.4 { r.range(0.0, 700.0) } else { 0.0 }).collect();
                let mut a = base_heights(&hf, hh, gap, tabbed);
                let mut b = a.clone();
                apply_min_heights(&mut a, &mins, tot);
                old_mins(&mut b, &mins, tot);
                assert_eq!(a, b);
            }
        }
    }

    #[test]
    fn layout_invariants() {
        // columns never overlap and heights never exceed the column unless minimums force it
        let mut r = Rng(42);
        for _ in 0..5000 {
            let n = 1 + (r.range(0.0, 8.0) as usize);
            let fr: Vec<f64> = (0..n).map(|_| r.range(0.1, 1.0)).collect();
            let (avail, gap) = (r.range(400.0, 3000.0), r.range(0.0, 30.0));
            let (sx, cw, total) = col_widths(&fr, avail, gap);
            for i in 1..n {
                assert!((sx[i] - (sx[i - 1] + cw[i - 1] + gap)).abs() < 1e-9);
            }
            assert!((total - (sx[n - 1] + cw[n - 1])).abs() < 1e-9);
            let hn = 1 + (r.range(0.0, 5.0) as usize);
            let hf: Vec<f64> = (0..hn).map(|_| if r.next() < 0.5 { 0.0 } else { r.range(0.1, 0.9) }).collect();
            let hh = r.range(600.0, 2000.0);
            let hs = base_heights(&hf, hh, gap, false);
            let sum: f64 = hs.iter().sum::<f64>() + (hn as f64 - 1.0) * gap;
            let floor = hn as f64 * MIN_WIN_H;
            if hh - (hn as f64 - 1.0) * gap >= floor {
                assert!(sum <= hh + 1.0, "sum {sum} > {hh}");
            }
        }
    }
}
