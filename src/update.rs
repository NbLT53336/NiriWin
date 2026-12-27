// Checks GitHub releases and downloads a newer version into the Downloads folder.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;

const REPO: &str = "https://github.com/NbLT53336/NiriWin/";
const LATEST: &str = "https://api.github.com/repos/NbLT53336/NiriWin/releases/latest";
pub(crate) const WM_UPDATE: u32 = 0x8000 + 77; // WM_APP range

#[link(name = "urlmon")]
extern "system" {
    fn URLDownloadToFileW(caller: *mut core::ffi::c_void, url: *const u16, file: *const u16, reserved: u32, status: *mut core::ffi::c_void) -> i32;
}
#[link(name = "wininet")]
extern "system" {
    fn DeleteUrlCacheEntryW(url: *const u16) -> i32;
}

enum Done {
    Newer(String),
    Latest,
    Saved(String),
    NoFile,
    Failed,
}

static BUSY: AtomicBool = AtomicBool::new(false);
static RESULT: Mutex<Option<Done>> = Mutex::new(None);

unsafe fn fetch(url: &str, file: &str) -> bool {
    let u = w(url);
    DeleteUrlCacheEntryW(u.as_ptr()); // otherwise an old answer comes back
    URLDownloadToFileW(null_mut(), u.as_ptr(), w(file).as_ptr(), 0, null_mut()) == 0
}

// "v2.5.1" -> [2, 5, 1]; trailing zeros are dropped so that 2.5 == 2.5.0
fn version(s: &str) -> Vec<u32> {
    let mut v: Vec<u32> = s.trim_start_matches(['v', 'V']).split('.')
        .map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0))
        .collect();
    while v.last() == Some(&0) {
        v.pop();
    }
    v
}

// every string value of `key` in the JSON text
fn values<'a>(json: &'a str, key: &str) -> Vec<&'a str> {
    let pat = format!("\"{key}\"");
    json.split(pat.as_str()).skip(1).filter_map(|rest| {
        rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?.split('"').next()
    }).collect()
}

unsafe fn work(download: bool) -> Done {
    let tmp = std::env::temp_dir().join(format!("NiriWin-release-{}.json", std::process::id()));
    let ok = fetch(LATEST, &tmp.to_string_lossy());
    let json = if ok { std::fs::read_to_string(&tmp).unwrap_or_default() } else { String::new() };
    let _ = std::fs::remove_file(&tmp);
    let tag = match values(&json, "tag_name").first() {
        Some(t) => t.to_string(),
        None => return Done::Failed,
    };
    if version(&tag) <= version(env!("CARGO_PKG_VERSION")) {
        return Done::Latest;
    }
    if !download {
        return Done::Newer(tag);
    }
    let urls: Vec<&str> = values(&json, "browser_download_url").into_iter().filter(|u| u.starts_with(REPO)).collect();
    let pick = |ext: &str| urls.iter().find(|u| u.to_ascii_lowercase().ends_with(ext)).map(|u| (*u, ext.to_string()));
    let (url, ext) = match pick(".exe").or_else(|| pick(".zip")) {
        Some(x) => x,
        None => return Done::NoFile,
    };
    let dir = std::env::var("USERPROFILE").map(|p| std::path::Path::new(&p).join("Downloads")).ok()
        .filter(|d| d.is_dir()).unwrap_or_else(std::env::temp_dir);
    let name: String = tag.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-').collect();
    let file = dir.join(format!("NiriWin-{name}{ext}")).to_string_lossy().into_owned();
    if fetch(url, &file) { Done::Saved(file) } else { Done::Failed }
}

// runs in the background; the answer comes back as WM_UPDATE to the main window
pub(crate) unsafe fn check(download: bool) {
    if BUSY.swap(true, SeqCst) {
        return;
    }
    let main = g().hmain as usize;
    std::thread::spawn(move || {
        let done = unsafe { work(download) };
        if let Ok(mut r) = RESULT.lock() {
            *r = Some(done);
        }
        BUSY.store(false, SeqCst);
        // the silent check at start (lparam 0) only speaks up about a new version
        unsafe { PostMessageW(main as HWND, WM_UPDATE, 0, download as LPARAM) };
    });
}

pub(crate) unsafe fn report(asked: bool) {
    let done = match RESULT.lock().ok().and_then(|mut r| r.take()) {
        Some(d) => d,
        None => return,
    };
    match done {
        Done::Newer(v) => balloon("NiriWin", &format!("{}: {v}. {}", t("New version available", "Доступна новая версия"),
                                                     t("Download it on the About page", "Скачайте её на странице «О программе»"))),
        Done::Saved(file) => {
            balloon("NiriWin", t("The new version is in your Downloads folder", "Новая версия сохранена в «Загрузки»"));
            windows_sys::Win32::UI::Shell::ShellExecuteW(null_mut(), w("open").as_ptr(), w("explorer.exe").as_ptr(),
                                                         w(&format!("/select,\"{file}\"")).as_ptr(), null(), SW_SHOWNORMAL);
        }
        Done::NoFile => {
            windows_sys::Win32::UI::Shell::ShellExecuteW(null_mut(), w("open").as_ptr(), w(&format!("{REPO}releases")).as_ptr(),
                                                         null(), null(), SW_SHOWNORMAL);
        }
        Done::Latest if asked => balloon("NiriWin", t("You have the latest version", "У вас последняя версия")),
        Done::Failed if asked => balloon("NiriWin", t("Could not check for updates", "Не удалось проверить обновления")),
        _ => {}
    }
}
