//! El diálogo de Windows puede mantener extensiones del shell en memoria.
//! Solo Guardar como abre otra instancia temporal, que devuelve la ruta
//! por una tubería privada. La imagen nunca sale del proceso de captura.
use std::{
    ffi::OsString,
    io::{self, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::AsRawHandle,
    },
    path::PathBuf,
    process::{Command, Stdio},
    thread,
};
use windows_sys::Win32::{
    Foundation::*,
    UI::{
        Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled},
        WindowsAndMessaging::*,
    },
};

const FLAG: &str = "--fashot-save-dialog";

pub fn run_if_requested() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != FLAG {
        return None;
    }
    let owner = args
        .next()
        .and_then(|s| s.to_str()?.parse::<usize>().ok())
        .unwrap_or(0) as HWND;
    if owner.is_null() || unsafe { IsWindow(owner) } == 0 {
        return Some(1);
    }
    let result = crate::export::choose(owner, &crate::export::name()).and_then(|path| {
        if let Some(path) = path {
            let bytes: Vec<u8> = path
                .as_os_str()
                .encode_wide()
                .flat_map(u16::to_le_bytes)
                .collect();
            let mut out = io::stdout().lock();
            out.write_all(&bytes)?;
            out.flush()?;
        }
        Ok(())
    });
    Some(i32::from(result.is_err()))
}

fn decode(bytes: &[u8]) -> io::Result<Option<PathBuf>> {
    if bytes.is_empty() {
        return Ok(None);
    }
    let (words, tail) = bytes.as_chunks::<2>();
    let wide: Vec<_> = words.iter().copied().map(u16::from_le_bytes).collect();
    let path = PathBuf::from(OsString::from_wide(&wide));
    if !tail.is_empty()
        || wide.contains(&0)
        || !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        return Err(io::Error::other(
            "La ruta devuelta por el diálogo no es válida.",
        ));
    }
    Ok(Some(path))
}

pub fn choose(owner: HWND) -> io::Result<Option<PathBuf>> {
    let exe = std::env::current_exe()?;
    let id = (owner as usize).to_string();
    // Drenar la tubería incluso si la ruta supera la capacidad del búfer.

    let child = Command::new(exe)
        .args([FLAG, &id])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // El permiso se limita al selector que acaba de iniciar el usuario.
    unsafe {
        AllowSetForegroundWindow(child.id());
    }
    let worker = thread::Builder::new().spawn(move || child.wait_with_output())?;
    let handle = worker.as_raw_handle();
    // El diálogo modal envía mensajes síncronos a su propietario. Atenderlos
    // sin sondeo ni reentradas por atajos, hasta que termine el lector.
    unsafe {
        loop {
            match MsgWaitForMultipleObjectsEx(
                1,
                &handle,
                u32::MAX,
                QS_SENDMESSAGE | QS_PAINT,
                MWMO_INPUTAVAILABLE,
            ) {
                WAIT_OBJECT_0 => break,
                WAIT_FAILED => return Err(io::Error::last_os_error()),
                _ => {
                    let mut msg = MSG::default();
                    if PeekMessageW(
                        &mut msg,
                        std::ptr::null_mut(),
                        WM_PAINT,
                        WM_PAINT,
                        PM_REMOVE | PM_QS_SENDMESSAGE | PM_QS_PAINT,
                    ) != 0
                    {
                        if msg.message == WM_QUIT {
                            PostQuitMessage(msg.wParam as i32);
                            return Ok(None);
                        }
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
    }
    // Si el selector terminó de forma inesperada, recuperar la ventana propietaria.
    unsafe {
        if IsWindow(owner) != 0 && IsWindowEnabled(owner) == 0 {
            EnableWindow(owner, 1);
        }
    }
    let output = worker
        .join()
        .map_err(|_| io::Error::other("Error al cerrar el diálogo."))??;
    if !output.status.success() {
        return Err(io::Error::other(
            "No se pudo obtener el destino. Elige un nombre con extensión .png.",
        ));
    }
    decode(&output.stdout)
}

#[test]
fn dialog_protocol() {
    let encode = |s: &str| {
        s.encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
    };
    let p = r"C:\Imágenes\prueba 🦀.PNG";
    assert_eq!(decode(&encode(p)).unwrap(), Some(PathBuf::from(p)));
    assert!(decode(&[]).unwrap().is_none());
    for bad in [
        vec![1],
        encode("texto.png"),
        encode(r"C:\otro.jpg"),
        encode("C:\\a\0.png"),
    ] {
        assert!(decode(&bad).is_err());
    }
}
