use std::sync::atomic::{AtomicIsize, Ordering};

const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1: u32 = 19;

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static VIEWER_HWND: AtomicIsize = AtomicIsize::new(0);

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(hwnd: isize, attribute: u32, value: *const i32, size: u32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(callback: unsafe extern "system" fn(isize, isize) -> i32, lparam: isize) -> i32;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetWindowTextW(hwnd: isize, text: *mut u16, max_count: i32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcessId() -> u32;
}

pub fn set_main(hwnd: isize, dark: bool) {
    MAIN_HWND.store(hwnd, Ordering::SeqCst);
    apply_dark(hwnd, dark);
}

pub fn set_viewer(hwnd: isize, dark: bool) {
    VIEWER_HWND.store(hwnd, Ordering::SeqCst);
    apply_dark(hwnd, dark);
}

pub fn clear_viewer() {
    VIEWER_HWND.store(0, Ordering::SeqCst);
}

pub fn apply_current(dark: bool) {
    apply_dark(MAIN_HWND.load(Ordering::SeqCst), dark);
    apply_dark(VIEWER_HWND.load(Ordering::SeqCst), dark);
}

fn apply_dark(hwnd: isize, dark: bool) {
    if hwnd == 0 {
        return;
    }
    let value: i32 = i32::from(dark);
    let size = std::mem::size_of::<i32>() as u32;
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &value, size);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1,
            &value,
            size,
        );
    }
}

struct Search {
    pid: u32,
    title: String,
    found: isize,
}

unsafe extern "system" fn enum_proc(hwnd: isize, lparam: isize) -> i32 {
    let search = unsafe { &mut *(lparam as *mut Search) };
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid != search.pid {
        return 1;
    }

    let mut buffer = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    if len > 0 {
        let title = String::from_utf16_lossy(&buffer[..len as usize]);
        if title == search.title {
            search.found = hwnd;
            return 0;
        }
    }
    1
}

pub fn find_window(title: &str) -> Option<isize> {
    let mut search = Search {
        pid: unsafe { GetCurrentProcessId() },
        title: title.to_string(),
        found: 0,
    };
    unsafe {
        EnumWindows(enum_proc, &mut search as *mut Search as isize);
    }
    (search.found != 0).then_some(search.found)
}
