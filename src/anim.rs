// Animation: frame pacer (one tick per display refresh) and the per-frame stepper.
use super::*;

// ---------- animation ----------
// damped spring (slight overshoot); w = stiffness in rad/s
// frame pacer: one WM_TIMER per display refresh while something moves (SetTimer is coarse and jittery)
pub(crate) const F_WIN: usize = 0;
pub(crate) const F_OV: usize = 1;
pub(crate) const F_SET: usize = 2;
pub(crate) const F_PILL: usize = 3;
pub(crate) const F_DRAG: usize = 4;
pub(crate) const T_FADE: usize = 90;
pub(crate) static FR_HW: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];
pub(crate) static FR_ID: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];
pub(crate) static FR_PEND: [AtomicBool; 5] = [const { AtomicBool::new(false) }; 5];
pub(crate) static FR_THREAD: OnceLock<std::thread::Thread> = OnceLock::new();

pub(crate) fn frames_on(slot: usize, hw: HWND, id: usize) {
    FR_ID[slot].store(id, SeqCst);
    if FR_HW[slot].swap(hw as usize, SeqCst) != hw as usize {
        FR_PEND[slot].store(false, SeqCst);
    }
    FR_THREAD.get_or_init(|| std::thread::spawn(|| {
      use windows_sys::Win32::System::Threading::*;
      unsafe {
        SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
      }
      loop {
        if FR_HW.iter().all(|h| h.load(SeqCst) == 0) {
            std::thread::park();
            continue;
        }
        unsafe {
            if DwmFlush() < 0 {
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
            for i in 0..5 {
                let h = FR_HW[i].load(SeqCst);
                if h != 0 && !FR_PEND[i].swap(true, SeqCst) && PostMessageW(h as HWND, WM_TIMER, FR_ID[i].load(SeqCst), 0) == 0 {
                    FR_PEND[i].store(false, SeqCst);
                }
            }
        }
      }
    }).thread().clone()).unpark();
    unsafe { windows_sys::Win32::System::Threading::SetThreadPriority(windows_sys::Win32::System::Threading::GetCurrentThread(), windows_sys::Win32::System::Threading::THREAD_PRIORITY_ABOVE_NORMAL); }
}
pub(crate) fn frames_off(slot: usize) {
    FR_HW[slot].store(0, SeqCst);
}
pub(crate) fn frame_done(slot: usize) {
    FR_PEND[slot].store(false, SeqCst);
}

pub(crate) unsafe fn step() {
    let s = g();
    let mut now = 0i64;
    QueryPerformanceCounter(&mut now);
    let mut dt = (now - s.qlast) as f64 / s.qf as f64;
    s.qlast = now;
    dt = dt.clamp(0.001, 0.05);
    let a = if s.cfg.anim_win { 1.0 - (-dt * s.cfg.speed).exp() } else { 1.0 };
    let a_ws = if s.cfg.anim_ws { 1.0 - (-dt * s.cfg.speed).exp() } else { 1.0 };
    let (spr_w, spr_ws, spd) = (s.cfg.anim_win, s.cfg.anim_ws, s.cfg.speed);
    let z = if s.cfg.spring { 0.72 } else { 1.0 };
    let total: usize = s.mons.iter().map(|m| m.ws.iter().map(|w| w.cols.iter().map(|c| c.w.len()).sum::<usize>()).sum::<usize>()).sum();
    let tk = windows_sys::Win32::System::SystemInformation::GetTickCount64();
    let mut moving = false;
    let mut dp = if total > 0 { BeginDeferWindowPos(total as i32) } else { null_mut() };
    let park_y = GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN) + 100;
    // reused buffer: no allocation per frame
    static mut RCS: Vec<RECT> = Vec::new();
    let rcs = &mut *std::ptr::addr_of_mut!(RCS);
    rcs.clear();
    rcs.extend(s.mons.iter().map(|m| m.rc));
    let drag_h = match s.drag { Some(d) => d.h, None => null_mut() };
    let ov_on = !s.ov.is_null();
    for mi in 0..s.mons.len() {
        let mon = &mut s.mons[mi];
        let wa = mon.wa;
        let hs = (wa.bottom - wa.top) as f64;
        let mut cam = mon.cam_y;
        let camt = mon.cam_t;
        let mrc = mon.rc;
        if spr_ws {
            let mut v = mon.cam_v;
            spring_to(&mut cam, &mut v, camt, dt, spd, z, 0.5, &mut moving);
            mon.cam_v = v;
        } else {
            ease(&mut cam, camt, a_ws, &mut moving);
        }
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
                    if spr_w {
                        spring_to(&mut win.cx, &mut win.vx, ttx, dt, spd, z, 0.5, &mut moving);
                        spring_to(&mut win.cy, &mut win.vy, tty, dt, spd, z, 0.5, &mut moving);
                    } else {
                        ease(&mut win.cx, ttx, a, &mut moving);
                        ease(&mut win.cy, tty, a, &mut moving);
                    }
                    if spr_w {
                        spring_to(&mut win.cw, &mut win.vw, ttw, dt, spd, 1.0, 0.5, &mut moving);
                        spring_to(&mut win.ch, &mut win.vh, tth, dt, spd, 1.0, 0.5, &mut moving);
                    } else {
                        ease(&mut win.cw, ttw, a, &mut moving);
                        ease(&mut win.ch, tth, a, &mut moving);
                    }
                    if tk.wrapping_sub(win.chk_t) >= 150 {
                        win.chk_t = tk;
                        win.zm = IsZoomed(win.h) != 0;
                        win.sk = !win.zm && (IsIconic(win.h) != 0 || (win.fs == 0 && fullscreen(win.h)));
                    }
                    if win.zm {
                        win.applied = false;
                        continue;
                    }
                    if win.sk {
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
                    let mut fl = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOCOPYBITS;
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
        frames_off(F_WIN);
        s.anim_on = false;
    }
    update_border();
}

pub(crate) unsafe fn start_anim() {
    let s = g();
    // Always apply from the timer, never synchronously: step() syncs focus from the
    // foreground window (update_border), so running it inside layout() - before the
    // caller has moved focus - reverted the action. Without animations it is a 1-shot timer.
    if !s.anim_on {
        s.anim_on = true;
        QueryPerformanceCounter(&mut s.qlast);
        if s.cfg.anim_win || s.cfg.anim_ws {
            frames_on(F_WIN, s.hmain, T_ANIM);
        } else {
            SetTimer(s.hmain, T_ANIM, 1, None);
        }
    }
}
