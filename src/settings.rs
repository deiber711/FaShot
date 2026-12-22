use crate::startup;
use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{
            Controls::{CheckDlgButton, IsDlgButtonChecked},
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const OPTION: *const u16 = w!("Software\\FaShot");
const VALUE: *const u16 = w!("CaptureShortcut");
const MODS: [(u32, &str); 3] = [
    (MOD_CONTROL, "Ctrl"),
    (MOD_SHIFT, "Mayús"),
    (MOD_ALT, "Alt"),
];
const SPECIAL: &[(u16, &str)] = &[
    (VK_SNAPSHOT, "Impr Pant"),
    (VK_PAUSE, "Pausa"),
    (VK_INSERT, "Insert"),
    (VK_HOME, "Inicio"),
    (VK_END, "Fin"),
    (VK_PRIOR, "Re Pág"),
    (VK_NEXT, "Av Pág"),
    (VK_SCROLL, "Bloq Despl"),
    (VK_SPACE, "Espacio"),
    (VK_DELETE, "Supr"),
];
fn keys() -> impl Iterator<Item = u16> {
    SPECIAL
        .iter()
        .map(|v| v.0)
        .chain((VK_F1..=VK_F24).filter(|&k| k != VK_F12))
        .chain(VK_A..=VK_Z)
        .chain(VK_0..=VK_9)
        .chain(VK_NUMPAD0..=VK_DIVIDE)
        .chain(VK_LEFT..=VK_DOWN)
        .chain(VK_OEM_1..=VK_OEM_3)
        .chain(VK_OEM_4..=VK_OEM_8)
        .chain([
            VK_OEM_102, VK_BACK, VK_RETURN, VK_TAB, VK_CAPITAL, VK_NUMLOCK,
        ])
}
fn key_name(k: u16) -> String {
    if let Some((_, name)) = SPECIAL.iter().find(|v| v.0 == k) {
        return name.to_string();
    }
    match k {
        VK_F1..=VK_F24 => format!("F{}", k - VK_F1 + 1),
        VK_NUMPAD0..=VK_NUMPAD9 => format!("Num {}", k - VK_NUMPAD0),
        VK_A..=VK_Z | VK_0..=VK_9 => (k as u8 as char).to_string(),
        _ => unsafe {
            // Resolver signos y teclas especiales con la distribución activa.
            let code = MapVirtualKeyW(k as u32, MAPVK_VK_TO_VSC_EX);
            let mut buf = [0u16; 64];
            let param = ((code & 255) << 16) | if code >> 8 == 0xe0 { 1 << 24 } else { 0 };
            let n = GetKeyNameTextW(param as i32, buf.as_mut_ptr(), 64);
            if n > 0 {
                String::from_utf16_lossy(&buf[..n as usize])
            } else {
                format!("Tecla {k}")
            }
        },
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
struct Shortcut {
    key: u16,
    mods: u32,
}
const DEFAULT: Shortcut = Shortcut {
    key: VK_F9,
    mods: MOD_CONTROL | MOD_SHIFT,
};
impl Shortcut {
    fn encode(self) -> u32 {
        self.key as u32 | (self.mods << 16)
    }
    fn decode(value: u32) -> Option<Self> {
        let key = value as u16;
        let mods = value >> 16;
        (keys().any(|k| k == key) && mods & !(MOD_CONTROL | MOD_ALT | MOD_SHIFT) == 0)
            .then_some(Self { key, mods })
    }
    fn label(self) -> String {
        let mut text = String::new();
        for (flag, name) in MODS {
            if self.mods & flag != 0 {
                text.push_str(name);
                text.push_str(" + ");
            }
        }
        text.push_str(&key_name(self.key));
        text
    }
    fn load() -> Self {
        let mut raw = 0u32;
        let mut size = 4;
        // El registro solo puede aportar un DWORD con teclas y modificadores conocidos.
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                OPTION,
                VALUE,
                RRF_RT_REG_DWORD,
                null_mut(),
                (&raw mut raw).cast(),
                &mut size,
            )
        };
        if result == ERROR_SUCCESS {
            Self::decode(raw).unwrap_or(DEFAULT)
        } else {
            DEFAULT
        }
    }
    fn save(self) -> bool {
        let value = self.encode();
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                OPTION,
                VALUE,
                REG_DWORD,
                (&raw const value).cast(),
                4,
            ) == ERROR_SUCCESS
        }
    }
}
thread_local! {
    static PENDING:Cell<Shortcut>=const{Cell::new(DEFAULT)};
    static LISTENING:Cell<HWND>=const{Cell::new(null_mut())};
    static CURRENT:Cell<Shortcut>=const{Cell::new(DEFAULT)};
    static ID:Cell<i32>=const{Cell::new(0)};
    static OPEN:Cell<bool>=const{Cell::new(false)};
}

pub fn label() -> String {
    if ID.get() == 0 {
        "Sin atajo".into()
    } else {
        CURRENT.get().label()
    }
}
pub fn matches(id: usize) -> bool {
    if id == 0 || id != ID.get() as usize {
        return false;
    }
    if OPEN.get() {
        let d = LISTENING.get();
        if !d.is_null() && unsafe { GetForegroundWindow() == d } {
            select(d, CURRENT.get());
        }
        return false;
    }
    true
}
pub fn is_open() -> bool {
    OPEN.get()
}
pub fn release(hwnd: HWND) {
    let id = ID.replace(0);
    if id != 0 {
        unsafe {
            UnregisterHotKey(hwnd, id);
        }
    }
}
pub fn init(hwnd: HWND) -> bool {
    let choice = Shortcut::load();
    CURRENT.set(choice);
    if unsafe { RegisterHotKey(hwnd, 1, choice.mods | MOD_NOREPEAT, choice.key as u32) } == 0 {
        return false;
    }
    ID.set(1);
    true
}

fn apply(hwnd: HWND, next: Shortcut, autostart: Option<bool>) -> Result<(), &'static str> {
    apply_with(hwnd, next, autostart, Shortcut::save)
}
fn apply_with(
    hwnd: HWND,
    next: Shortcut,
    autostart: Option<bool>,
    persist: impl Fn(Shortcut) -> bool,
) -> Result<(), &'static str> {
    let old = CURRENT.get();
    let replace = old != next || ID.get() == 0;
    let new_id = if ID.get() == 1 { 2 } else { 1 };
    // Reservar el nuevo atajo antes de soltar el actual.
    unsafe {
        if replace && RegisterHotKey(hwnd, new_id, next.mods | MOD_NOREPEAT, next.key as u32) == 0 {
            return Err("Windows u otra aplicación ya usa ese atajo. Elige otra combinación.");
        }
        let changed = next != old;
        if changed && !persist(next) {
            if replace {
                UnregisterHotKey(hwnd, new_id);
            }
            return Err("No se pudo guardar el atajo.");
        }
        if let Some(wanted) = autostart
            && startup::setting(false) != Ok(wanted)
            && startup::setting(true).is_err()
        {
            if replace {
                UnregisterHotKey(hwnd, new_id);
            }
            if changed {
                persist(old);
            }
            return Err("No se pudo cambiar el inicio automático.");
        }
        if replace {
            release(hwnd);
            ID.set(new_id);
            CURRENT.set(next);
        }
    }
    Ok(())
}

fn caption(d: HWND, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        SetDlgItemTextW(d, 111, wide.as_ptr());
    }
}

fn select(d: HWND, s: Shortcut) {
    LISTENING.set(null_mut());
    PENDING.set(s);
    caption(d, &s.label());
    unsafe {
        SetDlgItemTextW(d, 102, w!("&Cambiar atajo"));
        SetDlgItemTextW(
            d,
            112,
            w!("Pulsa Cambiar atajo y presiona una tecla sola o junto con Ctrl, Mayús o Alt."),
        );
        EnableWindow(GetDlgItem(d, 1), 1);
    }
}
fn listen(d: HWND) {
    unsafe {
        let button = GetDlgItem(d, 102);
        SetFocus(button);
        LISTENING.set(d);
        caption(d, "Pulsa el nuevo atajo…");
        SetDlgItemTextW(d, 102, w!("Detener"));
        SetDlgItemTextW(
            d,
            112,
            w!("Mantén los modificadores y pulsa la tecla principal. Esc cancela el cambio."),
        );
        EnableWindow(GetDlgItem(d, 1), 0);
    }
}

fn input(d: HWND, key: u16, mods: u32) {
    match key {
        VK_ESCAPE => select(d, PENDING.get()),
        VK_CONTROL | VK_SHIFT | VK_MENU | VK_LSHIFT..=VK_RMENU => {}
        _ if keys().any(|k| k == key) && mods & MOD_WIN == 0 => select(d, Shortcut { key, mods }),
        _ => caption(d, "Tecla no disponible. Prueba otra o pulsa Esc."),
    }
}

// Solo recibe mensajes del botón enfocado durante la edición del atajo.
unsafe extern "system" fn keyboard(
    button: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> isize {
    unsafe {
        let d = GetParent(button);
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(button, Some(keyboard), 1);
        } else if LISTENING.get() == d && !d.is_null() {
            match msg {
                WM_GETDLGCODE => return DLGC_WANTALLKEYS as isize,
                WM_KILLFOCUS => select(d, PENDING.get()),
                WM_CHAR | WM_SYSCHAR => return 0,
                WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
                    let up = matches!(msg, WM_KEYUP | WM_SYSKEYUP);
                    if (up && wp as u16 == VK_SNAPSHOT) || (!up && lp & (1 << 30) == 0) {
                        let mut mods = 0;
                        for (key, flag) in [
                            (VK_CONTROL, MOD_CONTROL),
                            (VK_SHIFT, MOD_SHIFT),
                            (VK_MENU, MOD_ALT),
                            (VK_LWIN, MOD_WIN),
                            (VK_RWIN, MOD_WIN),
                        ] {
                            if GetKeyState(key as i32) < 0 {
                                mods |= flag;
                            }
                        }
                        input(d, wp as u16, mods);
                    }
                    return 0;
                }
                _ => {}
            }
        }
        DefSubclassProc(button, msg, wp, lp)
    }
}
// Los controles y el propietario pertenecen al hilo que abre DialogBoxParamW.
unsafe extern "system" fn procedure(d: HWND, msg: u32, wp: usize, _: isize) -> isize {
    unsafe {
        match msg {
            WM_INITDIALOG => {
                if SetWindowSubclass(GetDlgItem(d, 102), Some(keyboard), 1, 0) == 0 {
                    EndDialog(d, -1);
                    return 1;
                }
                select(d, CURRENT.get());
                match startup::setting(false) {
                    Ok(value) => {
                        CheckDlgButton(d, 101, value as u32);
                    }
                    Err(()) => {
                        EnableWindow(GetDlgItem(d, 101), 0);
                        SetDlgItemTextW(d, 101, w!("Iniciar con Windows (otra ruta o sin acceso)"));
                    }
                }
                1
            }
            WM_COMMAND => match wp as u16 {
                102 => {
                    if LISTENING.get() == d {
                        select(d, PENDING.get());
                    } else {
                        listen(d);
                    }
                    1
                }
                106 => {
                    select(d, DEFAULT);
                    1
                }
                2 => {
                    EndDialog(d, 0);
                    1
                }
                1 => {
                    let Shortcut { key, mods } = PENDING.get();
                    if mods == 0
                        && !(VK_F1..=VK_F24).contains(&key)
                        && !matches!(key, VK_SNAPSHOT | VK_PAUSE | VK_SCROLL)
                        && MessageBoxW(
                            d,
                            w!(
                                "Esta tecla dejará de funcionar normalmente en otras aplicaciones mientras FaShot esté activo. ¿Quieres usarla sola?"
                            ),
                            w!("FaShot"),
                            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                        ) != IDYES
                    {
                        return 1;
                    }
                    let auto = (IsWindowEnabled(GetDlgItem(d, 101)) != 0)
                        .then(|| IsDlgButtonChecked(d, 101) == 1);
                    match apply(GetWindow(d, GW_OWNER), Shortcut { key, mods }, auto) {
                        Ok(()) => {
                            EndDialog(d, 1);
                        }
                        Err(e) => crate::error(d, e),
                    }
                    1
                }
                _ => 0,
            },
            WM_CLOSE => {
                EndDialog(d, 0);
                1
            }
            _ => 0,
        }
    }
}
pub fn open(hwnd: HWND) {
    if OPEN.replace(true) {
        return;
    }
    let result = unsafe {
        DialogBoxParamW(
            GetModuleHandleW(std::ptr::null()),
            std::ptr::without_provenance(2),
            hwnd,
            Some(procedure),
            0,
        )
    };
    LISTENING.set(null_mut());
    OPEN.set(false);
    if result < 0 {
        crate::error(hwnd, "No se pudieron abrir los ajustes.")
    }
    if result == 1 {
        crate::icon(hwnd, windows_sys::Win32::UI::Shell::NIM_MODIFY);
    }
}
#[test]
fn shortcut_values() {
    for key in keys() {
        for mods in 0..8 {
            let s = Shortcut { key, mods };
            assert_eq!(Shortcut::decode(s.encode()), Some(s));
        }
    }
    assert_eq!(DEFAULT.label(), "Ctrl + Mayús + F9");
    assert_eq!(Shortcut::decode(0), None);
    assert_eq!(Shortcut::decode(VK_F12 as u32), None);
    assert_eq!(Shortcut::decode(DEFAULT.encode() | 0x80000000), None);
}

// Mientras se edita, las teclas pertenecen al editor, incluso si el atajo
// global elegido es una letra sola, Ctrl+C o Ctrl+S.
pub fn pause(hwnd: HWND) {
    if ID.get() != 0 {
        release(hwnd);
        PAUSED.set(true);
    }
}
thread_local! {static PAUSED:Cell<bool>=const{Cell::new(false)};}
pub fn resume(hwnd: HWND) {
    if PAUSED.replace(false) && ID.get() == 0 {
        let s = CURRENT.get();
        if apply(hwnd, s, None).is_err() {
            crate::icon(hwnd, windows_sys::Win32::UI::Shell::NIM_MODIFY);
            crate::error(
                hwnd,
                "El atajo dejó de estar disponible. Elige otro en Ajustes.",
            );
        }
    }
}

#[test]
fn controls_roundtrip() {
    unsafe {
        let d = CreateDialogParamW(
            GetModuleHandleW(std::ptr::null()),
            std::ptr::without_provenance(2),
            null_mut(),
            Some(procedure),
            0,
        );
        assert!(!d.is_null());
        let button = GetDlgItem(d, 102);
        SendMessageW(d, WM_COMMAND, 102, 0);
        assert_eq!(LISTENING.get(), d);
        assert_eq!(
            SendMessageW(button, WM_GETDLGCODE, 0, 0),
            DLGC_WANTALLKEYS as isize
        );
        input(d, VK_CONTROL, MOD_CONTROL);
        assert_eq!(LISTENING.get(), d);
        // Simular modificadores solo en la cola de este hilo y restaurarla.
        let mut original = [0u8; 256];
        assert_ne!(GetKeyboardState(original.as_mut_ptr()), 0);
        let mut state = [0u8; 256];
        state[VK_CONTROL as usize] = 128;
        state[VK_MENU as usize] = 128;
        state[VK_LCONTROL as usize] = 128;
        state[VK_LMENU as usize] = 128;
        assert_ne!(SetKeyboardState(state.as_ptr()), 0);
        SendMessageW(button, WM_SYSKEYDOWN, VK_K as usize, 0);
        assert_ne!(SetKeyboardState(original.as_ptr()), 0);
        assert_eq!(PENDING.get().label(), "Ctrl + Alt + K");
        listen(d);
        SendMessageW(button, WM_KEYDOWN, VK_ESCAPE as usize, 0);
        assert_eq!(PENDING.get().key, VK_K);
        listen(d);
        input(d, VK_F12, 0);
        assert_eq!(LISTENING.get(), d);
        SendMessageW(button, WM_KEYUP, VK_SNAPSHOT as usize, 0);
        assert_eq!(PENDING.get().key, VK_SNAPSHOT);
        listen(d);
        input(d, VK_OEM_COMMA, MOD_SHIFT);
        assert!(PENDING.get().label().starts_with("Mayús + "));
        listen(d);
        SendMessageW(button, WM_KILLFOCUS, 0, 0);
        assert!(LISTENING.get().is_null());
        assert_eq!(PENDING.get().key, VK_OEM_COMMA);
        SendMessageW(d, WM_COMMAND, 106, 0);
        assert_eq!(PENDING.get(), DEFAULT);
        DestroyWindow(d);
    }
}

#[test]
#[ignore = "Requiere un escritorio interactivo con permisos de registro de atajos globales"]
fn conflict_keeps_current_shortcut() {
    // Dos ventanas de mensajes y almacenamiento local a la prueba.
    unsafe {
        let window = || {
            CreateWindowExW(
                0,
                w!("STATIC"),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        let first = window();
        let second = window();
        assert!(!first.is_null() && !second.is_null());
        let mods = MOD_CONTROL | MOD_ALT | MOD_SHIFT;
        let a = Shortcut { key: VK_F23, mods };
        let b = Shortcut { key: VK_F24, mods };
        let stored = Cell::new(DEFAULT);
        let save = |s| {
            stored.set(s);
            true
        };
        apply_with(first, a, None, save).unwrap();
        assert_ne!(RegisterHotKey(second, 7, mods, b.key as _), 0);
        assert!(apply_with(first, b, None, save).is_err());
        assert_eq!(stored.get(), a);
        assert_eq!(RegisterHotKey(second, 8, mods, a.key as _), 0);
        UnregisterHotKey(second, 7);
        assert!(apply_with(first, b, None, |_| false).is_err());
        apply_with(first, b, None, save).unwrap();
        assert_eq!(stored.get(), b);
        pause(first);
        assert_ne!(RegisterHotKey(second, 7, mods, b.key as _), 0);
        UnregisterHotKey(second, 7);
        resume(first);
        assert_eq!(RegisterHotKey(second, 7, mods, b.key as _), 0);
        release(first);
        DestroyWindow(second);
        DestroyWindow(first);
    }
}
