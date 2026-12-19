// Crash recovery. Windows of inactive workspaces are parked below the screen;
// if NiriWin dies they would stay there. Three layers bring them back:
//  1. panic hook / unhandled-exception filter (also log the fault),
//  2. a tiny watchdog process (NiriWin.exe --guard <pid>) that waits for the
//     main process to end - crash, kill, anything - and then rescues windows,
//  3. a rescue pass at every start.
use super::*;
use std::ffi::c_void;
use windows_sys::Win32::System::Diagnostics::Debug::*;

struct Rescue {
    vb: i32,
    wa: RECT,
    n: i32,
}

unsafe extern "system" fn rescue_cb(h: HWND, lp: LPARAM) -> BOOL {
    let st = &mut *(lp as *mut Rescue);
    if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
        return 1;
    }
    if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 || GetWindowTextLengthW(h) <= 0 {
        return 1;
    }
    let mut r: RECT = zeroed();
    // parked windows have their top edge 100px below the virtual screen
    if GetWindowRect(h, &mut r) == 0 || r.top < st.vb + 50 {
        return 1;
    }
    let o = (st.n % 10) * 30;
    SetWindowPos(h, null_mut(), st.wa.left + 40 + o, st.wa.top + 40 + o, 0, 0,
                 SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    st.n += 1;
    1
}

// moves every window parked off-screen back to the work area; returns how many
pub(crate) unsafe fn rescue() -> i32 {
    opacity_reset(); // windows we made translucent
    let vb = GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN);
    let mut wa: RECT = zeroed();
    if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as *mut c_void, 0) == 0 {
        wa = RECT { left: 0, top: 0, right: 800, bottom: 600 };
    }
    let mut st = Rescue { vb, wa, n: 0 };
    EnumWindows(Some(rescue_cb), &mut st as *mut Rescue as LPARAM);
    st.n
}

// "user32.dll+0x1234"
unsafe fn frame_name(a: usize) -> String {
    let mut hm: HMODULE = null_mut();
    if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, a as *const u16, &mut hm) == 0 {
        return format!("{a:#x}");
    }
    let mut b = [0u16; 260];
    let n = (GetModuleFileNameW(hm, b.as_mut_ptr(), 260) as usize).min(260);
    let full = String::from_utf16_lossy(&b[..n]);
    format!("{}+{:#x}", full.rsplit('\\').next().unwrap_or("?"), a.wrapping_sub(hm as usize))
}

unsafe extern "system" fn seh_filter(ep: *const EXCEPTION_POINTERS) -> i32 {
    let (code, addr) = if ep.is_null() || (*ep).ExceptionRecord.is_null() {
        (0u32, 0usize)
    } else {
        ((*(*ep).ExceptionRecord).ExceptionCode as u32, (*(*ep).ExceptionRecord).ExceptionAddress as usize)
    };
    let mut info = String::new();
    if !ep.is_null() && !(*ep).ExceptionRecord.is_null() && code == 0xC000_0005 {
        let r = &*(*ep).ExceptionRecord;
        info = format!(" {} address {:#x}", if r.ExceptionInformation[0] == 0 { "reading" } else if r.ExceptionInformation[0] == 1 { "writing" } else { "executing" }, r.ExceptionInformation[1]);
    }
    log_line(&format!("fatal exception {code:#010x} at {}{info}", frame_name(addr)));
    log_line(&format!("where: {}; last settings message: hwnd={:#x} msg={:#x}", CRUMB, LAST_MSG.0, LAST_MSG.1));
    let mut fr = [null_mut::<c_void>(); 32];
    let n = RtlCaptureStackBackTrace(0, 32, fr.as_mut_ptr(), null_mut()) as usize;
    let st: Vec<String> = fr[..n].iter().map(|a| frame_name(*a as usize)).collect();
    log_line(&format!("stack: {}", st.join(" < ")));
    let n = rescue();
    log_line(&format!("rescued {n} window(s)"));
    1 // EXCEPTION_EXECUTE_HANDLER: end the process
}

pub(crate) unsafe fn install() {
    SetUnhandledExceptionFilter(Some(seh_filter));
}

// the watchdog: runs in a separate process, sleeps until `pid` is gone
pub(crate) unsafe fn guard(pid: u32) {
    let p = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if p.is_null() {
        return;
    }
    WaitForSingleObject(p, INFINITE);
    let mut code = 0u32;
    GetExitCodeProcess(p, &mut code);
    CloseHandle(p);
    std::thread::sleep(std::time::Duration::from_millis(400));
    // a new instance is already running: its windows are not ours to touch
    let m = OpenMutexW(0x0010_0000, 0, w("NiriWin_SingleInstance").as_ptr());
    if !m.is_null() {
        CloseHandle(m);
        return;
    }
    let n = rescue();
    if code != 0 || n > 0 {
        log_line(&format!("guard: NiriWin ended with code {code:#x}, rescued {n} window(s)"));
    }
}

pub(crate) fn spawn_guard() {
    use std::os::windows::process::CommandExt;
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe)
            .arg("--guard")
            .arg(std::process::id().to_string())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn();
    }
}
