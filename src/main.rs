#![windows_subsystem = "windows"]
mod battery;
mod ble;
mod controller;
mod database;
mod discover;
mod gamepad;
mod gui;
mod hid;
mod protocols;
mod receivers;
mod state;
use battery::Peripheral;
use state::Model;
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::Mutex,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Registry::*, Threading::CreateMutexW},
        UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
    },
};

const TRAY: u32 = WM_APP + 1;
const DONE: u32 = WM_APP + 2;
const SHOW: u32 = WM_APP + 3;
const CLASS: *const u16 = w!("PowerShow.Tray.v1");
const STARTUP: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("PowerShow");
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn fill(buf: &mut [u16], s: &str) {
    let limit = buf.len().saturating_sub(1);
    for (b, c) in buf.iter_mut().take(limit).zip(s.encode_utf16()) {
        *b = c;
    }
}
thread_local! {
    static WINDOW:RefCell<Option<gui::Window>>=const {RefCell::new(None)};
    static STATE:RefCell<Model>=RefCell::new(Model::load());
    static ICON:HICON=unsafe{LoadImageW(GetModuleHandleW(null()),32512usize as *const u16, IMAGE_ICON,32,32,0)};
    static RESTART:u32=unsafe{RegisterWindowMessageW(w!("TaskbarCreated"))};
}
static RESULT: Mutex<Option<Option<Vec<Peripheral>>>> = Mutex::new(None);
unsafe fn tray(hwnd: HWND, action: u32, alert: &str) -> bool {
    let mut data: NOTIFYICONDATAW = zeroed();
    data.cbSize = size_of::<NOTIFYICONDATAW>() as _;
    data.hWnd = hwnd;
    data.uID = 1;
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = TRAY;
    data.hIcon = ICON.with(|i| *i);
    fill(&mut data.szTip, &STATE.with(|s| s.borrow().tip()));
    if !alert.is_empty() {
        data.uFlags |= NIF_INFO;
        data.dwInfoFlags = NIIF_INFO;
        fill(&mut data.szInfoTitle, "PowerShow · 电量偏低");
        fill(&mut data.szInfo, alert);
    }
    Shell_NotifyIconW(action, &data) != 0
}
unsafe fn refresh(hwnd: HWND, retry: bool) {
    let previous = STATE.with(|s| {
        let mut m = s.borrow_mut();
        if m.busy {
            m.pending |= retry;
            return None;
        }
        m.startup = is_startup();
        m.busy = true;
        Some(m.current.clone())
    });
    let Some(previous) = previous else { return };
    publish();
    std::thread::spawn(move || {
        let values = battery::poll(false, retry, &previous);
        *RESULT.lock().unwrap() = Some(values);
        PostMessageW(hwnd, DONE, 0, 0);
    });
}
unsafe fn is_startup() -> bool {
    let mut size = 0;
    RegGetValueW(
        HKEY_CURRENT_USER,
        STARTUP,
        NAME,
        RRF_RT_REG_SZ,
        null_mut(),
        null_mut(),
        &mut size,
    ) == 0
}
unsafe fn toggle_startup(hwnd: HWND, enabled: bool) {
    let status = if enabled {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, STARTUP, NAME)
    } else {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let path = wide(&format!("\"{}\" --background", exe.display()));
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            STARTUP,
            NAME,
            REG_SZ,
            path.as_ptr().cast(),
            (path.len() * 2) as _,
        )
    };
    STATE.with(|s| s.borrow_mut().startup = is_startup());
    publish();
    if status != 0 {
        MessageBoxW(hwnd, w!("未能更新开机自启设置。"), NAME, MB_ICONERROR);
    }
}
unsafe fn menu(hwnd: HWND) {
    let m = CreatePopupMenu();
    let start = is_startup();
    AppendMenuW(m, MF_STRING, 1, w!("查看电量"));
    AppendMenuW(m, MF_STRING, 2, w!("立即刷新"));
    AppendMenuW(
        m,
        MF_STRING | if start { MF_CHECKED } else { 0 },
        3,
        w!("开机自启"),
    );
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    AppendMenuW(m, MF_STRING, 4, w!("退出 PowerShow"));
    let mut p = zeroed();
    GetCursorPos(&mut p);
    SetForegroundWindow(hwnd);
    let id = TrackPopupMenu(
        m,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RIGHTALIGN,
        p.x,
        p.y,
        0,
        hwnd,
        null(),
    );
    DestroyMenu(m);
    PostMessageW(hwnd, WM_NULL, 0, 0);
    match id {
        1 => show(hwnd),
        2 => refresh(hwnd, true),
        3 => toggle_startup(hwnd, start),
        4 => {
            DestroyWindow(hwnd);
        }
        _ => {}
    }
}
fn publish() {
    WINDOW.with(|w| {
        if let Some(window) = w.borrow().as_ref() {
            STATE.with(|s| window.publish(&s.borrow()));
        }
    });
}
unsafe fn show(hwnd: HWND) {
    let started = WINDOW.with(|w| {
        let mut session = w.borrow_mut();
        if let Some(window) = session.as_ref() {
            window.focus();
        } else {
            let Ok(window) = gui::Window::start(hwnd) else {
                return false;
            };
            *session = Some(window);
        }
        true
    });
    if started {
        refresh(hwnd, false);
    } else {
        MessageBoxW(hwnd, w!("无法启动界面。"), NAME, MB_ICONERROR);
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        TRAY => match lp as u32 {
            WM_LBUTTONUP | NIN_BALLOONUSERCLICK => show(hwnd),
            WM_RBUTTONUP => menu(hwnd),
            _ => {}
        },
        SHOW => show(hwnd),
        WM_TIMER if wp == 1 => refresh(hwnd, true),
        WM_DEVICECHANGE if matches!(wp, 7 | 0x8000 | 0x8004) => {
            SetTimer(hwnd, 4, 1200, None);
            return 1;
        }
        WM_TIMER if wp == 4 => {
            KillTimer(hwnd, 4);
            refresh(hwnd, true);
        }
        WM_TIMER if wp == 5 => {
            if !STATE.with(|s| s.borrow().busy) {
                let before = STATE.with(|s| s.borrow().current.clone());
                std::thread::spawn(move || {
                    if discover::changed(&before) {
                        PostMessageW(hwnd, WM_APP + 4, 0, 0);
                    }
                });
            }
        }
        n if n == WM_APP + 4 => refresh(hwnd, false),
        WM_POWERBROADCAST if wp == PBT_APMRESUMEAUTOMATIC as usize => {
            refresh(hwnd, true);
            return 1;
        }
        WM_TIMER if wp == 2 => {
            publish();
        }
        WM_TIMER if wp == 3 => {
            if tray(hwnd, NIM_ADD, "") {
                KillTimer(hwnd, 3);
            }
        }
        DONE => {
            if let Some(values) = RESULT.lock().unwrap().take() {
                let alert = STATE.with(|s| s.borrow_mut().update(values));
                tray(hwnd, NIM_MODIFY, &alert);
                if STATE.with(|s| std::mem::take(&mut s.borrow_mut().pending)) {
                    refresh(hwnd, true);
                }
                publish();
            }
        }
        gui::ACTION => {
            if !WINDOW.with(|w| w.borrow().as_ref().is_some_and(|win| win.pid == lp as u32)) {
                return 0;
            }
            match wp {
                n if n == gui::Action::Ready as usize => {
                    publish();
                    WINDOW.with(|w| {
                        if let Some(window) = w.borrow().as_ref() {
                            window.focus()
                        }
                    });
                    SetTimer(hwnd, 2, 30000, None);
                }
                n if n == gui::Action::Refresh as usize => refresh(hwnd, true),
                n if n == gui::Action::ToggleAlerts as usize => {
                    STATE.with(|s| s.borrow_mut().toggle_alerts());
                    publish();
                }
                n if n == gui::Action::ToggleStartup as usize => toggle_startup(hwnd, is_startup()),
                _ => {}
            }
        }
        gui::CLOSED => {
            if WINDOW.with(|w| w.borrow().as_ref().is_some_and(|win| win.pid == wp as u32)) {
                WINDOW.with(|w| w.borrow_mut().take());
                KillTimer(hwnd, 2);
                if lp != 0 {
                    MessageBoxW(
                        hwnd,
                        w!("打开界面失败，请检查 Microsoft Edge WebView2 运行时。"),
                        NAME,
                        MB_ICONERROR,
                    );
                }
            }
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
        }
        WM_DESTROY => {
            WINDOW.with(|w| w.borrow_mut().take());
            tray(hwnd, NIM_DELETE, "");
            ICON.with(|i| {
                DestroyIcon(*i);
            });
            PostQuitMessage(0);
        }
        _ if msg != 0 && RESTART.with(|m| msg == *m) => {
            if !tray(hwnd, NIM_ADD, "") {
                SetTimer(hwnd, 3, 3000, None);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).is_some_and(|s| s == "--gui") {
        gui::run();
        return;
    }
    if args.iter().any(|s| s == "--check") {
        if args.iter().any(|s| s == "--verbose") {
            match database::DB.local {
                Ok(n) => println!("已加载 {n} 条本地手柄规则"),
                Err(()) => println!("手柄补充规则无效，已使用内置库"),
            };
        }
        let Some(items) = battery::poll(args.iter().any(|s| s == "--verbose"), true, &[]) else {
            eprintln!("设备枚举失败");
            std::process::exit(1)
        };
        let m = Model::default();
        for d in items {
            println!(
                "{}  {}  {}  {}{}",
                d.name,
                d.value(),
                d.source.title(),
                m.caption(&d),
                match d.reading {
                    battery::Reading::Live(level, charge, _) =>
                        format!(" · {} · {}", level.precision(), charge.title()),
                    _ => String::new(),
                }
            );
        }
        return;
    }
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let lock = CreateMutexW(null(), 0, w!("Local\\PowerShow-v1"));
        if lock == 0 {
            return;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let hwnd = FindWindowW(CLASS, null());
            if hwnd != 0 {
                PostMessageW(hwnd, SHOW, 0, 0);
            }
            CloseHandle(lock);
            return;
        }
        let module = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            lpszClassName: CLASS,
            hInstance: module,
            hCursor: LoadCursorW(0, IDC_ARROW),
            hIcon: ICON.with(|i| *i),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            NAME,
            WS_POPUP,
            0,
            0,
            1,
            1,
            0,
            0,
            module,
            null(),
        );
        if hwnd == 0 {
            return;
        }
        if !tray(hwnd, NIM_ADD, "") {
            SetTimer(hwnd, 3, 3000, None);
        }

        SetTimer(hwnd, 1, 300000, None);
        SetTimer(hwnd, 5, 30000, None);
        if !args.iter().any(|v| v == "--background") {
            show(hwnd)
        } else {
            refresh(hwnd, false)
        }
        let mut msg = zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        CloseHandle(lock);
    }
}
