#![windows_subsystem = "windows"]
mod capture;
mod clipboard;
mod dialog;
mod editor;
mod export;
mod overlay;
mod selection;
mod startup;
mod toolbar;
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const TRAY: u32 = WM_APP + 1;
const CLASS: *const u16 = w!("FaShot");
static RESTART: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

fn icon(hwnd: HWND, action: u32) -> bool {
    // El icono cargado desde el módulo es compartido y vive durante todo el proceso.
    unsafe {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as _,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: LoadIconW(GetModuleHandleW(null()), std::ptr::without_provenance(1)),
            ..Default::default()
        };
        let tip = concat!(
            "FaShot ",
            env!("CARGO_PKG_VERSION"),
            " · Ctrl + Mayús + F9 · Seleccionar área"
        );
        for (dest, c) in data.szTip.iter_mut().zip(tip.encode_utf16()) {
            *dest = c
        }
        Shell_NotifyIconW(action, &data) != 0
    }
}

fn menu(hwnd: HWND) {
    // El menú solo existe durante la interacción en el hilo de la ventana.
    unsafe {
        let m = CreatePopupMenu();
        if m.is_null() {
            return;
        }
        let mut pos = POINT::default();
        GetCursorPos(&mut pos);
        let flags = match startup::setting(false) {
            Ok(true) => MF_CHECKED,
            Ok(false) => 0,
            Err(()) => MF_GRAYED,
        };
        AppendMenuW(m, MF_STRING, 3, w!("Capturar área    Ctrl + Mayús + F9"));
        AppendMenuW(m, flags, 1, w!("Iniciar con Windows"));
        AppendMenuW(m, MF_STRING, 2, w!("Salir"));
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pos.x,
            pos.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(m);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        match id {
            3 => {
                PostMessageW(hwnd, WM_APP + 2, 0, 0);
            }
            1 if startup::setting(true).is_err() => {
                MessageBoxW(
                    hwnd,
                    w!("No se pudo cambiar el inicio automático."),
                    CLASS,
                    MB_ICONERROR,
                );
            }
            2 => {
                DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}

fn error(hwnd: HWND, message: &str) {
    let text: Vec<_> = message.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(hwnd, text.as_ptr(), CLASS, MB_ICONERROR | MB_SETFOREGROUND);
    }
}
// Windows entrega los mensajes en el hilo propietario de la ventana oculta.
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if let Some(result) = overlay::handle(hwnd, msg, wp, lp) {
            return result;
        }
        match msg {
            TRAY if matches!(lp as u32, WM_RBUTTONUP | WM_LBUTTONUP) => menu(hwnd),
            _ if (msg == WM_HOTKEY && wp == 1) || msg == WM_APP + 2 => {
                if let Err(e) = overlay::start(hwnd) {
                    error(hwnd, e);
                }
            }
            WM_DESTROY => {
                UnregisterHotKey(hwnd, 1);
                icon(hwnd, NIM_DELETE);
                PostQuitMessage(0);
            }
            _ if RESTART.get() == Some(&msg) => {
                icon(hwnd, NIM_ADD);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

fn main() {
    // Un único hilo mantiene el mutex y la ventana hasta salir del bucle bloqueante.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if let Some(status) = dialog::run_if_requested() {
            std::process::exit(status);
        }
        let lock = CreateMutexW(null(), 0, w!("Local\\FaShot.Instance"));
        if lock.is_null() {
            MessageBoxW(
                null_mut(),
                w!("Error al iniciar FaShot."),
                CLASS,
                MB_ICONERROR,
            );
            return;
        }
        if GetLastError() != ERROR_ALREADY_EXISTS && !run() {
            MessageBoxW(
                null_mut(),
                w!("No se pudo iniciar la ventana o el icono de FaShot."),
                CLASS,
                MB_ICONERROR,
            );
        }
        CloseHandle(lock);
    }
}

unsafe fn run() -> bool {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            style: CS_DBLCLKS,
            hCursor: LoadCursorW(null_mut(), IDC_CROSS),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return false;
        }
        let restart = RegisterWindowMessageW(w!("TaskbarCreated"));
        if restart != 0 {
            let _ = RESTART.set(restart);
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            CLASS,
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return false;
        }
        if !icon(hwnd, NIM_ADD) {
            DestroyWindow(hwnd);
            return false;
        }
        if RegisterHotKey(
            hwnd,
            1,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            VK_F9 as u32,
        ) == 0
        {
            MessageBoxW(
                hwnd,
                w!("Atajo no disponible. FaShot sigue en la bandeja."),
                CLASS,
                MB_ICONWARNING,
            );
        }
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => {
                    DestroyWindow(hwnd);
                    return false;
                }
                0 => return true,
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}
