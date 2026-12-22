use crate::{capture::Frame, selection::Area};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{DataExchange::*, Memory::*},
};
const CF_DIB: u32 = 8;
pub struct Dib(HGLOBAL);
impl Drop for Dib {
    fn drop(&mut self) {
        // Solo conserva propiedad antes de SetClipboardData.
        unsafe {
            GlobalFree(self.0);
        }
    }
}

pub fn prepare(frame: &Frame, a: Area) -> Result<Dib, &'static str> {
    if !a.valid() || a.l < 0 || a.t < 0 || a.r > frame.bounds.width || a.b > frame.bounds.height {
        return Err("Selecciona una zona antes de copiar.");
    }
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as _,
        biWidth: a.width(),
        biHeight: a.height(),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..Default::default()
    };
    let row = a.width() as usize * 4;
    let stride = frame.bounds.width as usize * 4;
    let src = frame.pixels();
    // CF_DIB positivo se almacena de abajo arriba. Un único bloque para Windows.
    unsafe {
        let mem = GlobalAlloc(
            GMEM_MOVEABLE,
            size_of_val(&header) + row * a.height() as usize,
        );
        if mem.is_null() {
            return Err("Memoria insuficiente.");
        }
        let dib = Dib(mem);
        let p = GlobalLock(mem).cast::<BITMAPINFOHEADER>();
        if p.is_null() {
            return Err("No se pudo preparar el portapapeles.");
        }
        p.write(header);
        let dest = p.add(1).cast::<u8>();
        for (i, y) in (a.t..a.b).rev().enumerate() {
            let start = y as usize * stride + a.l as usize * 4;
            std::ptr::copy_nonoverlapping(src.as_ptr().add(start), dest.add(i * row), row);
        }
        GlobalUnlock(mem);
        Ok(dib)
    }
}

pub fn copy(owner: HWND, dib: Dib) -> Result<(), &'static str> {
    // Abrir solo cuando los datos estén completos. Si falla se conserva la selección.
    unsafe {
        for attempt in 0..6 {
            if OpenClipboard(owner) != 0 {
                let sent = EmptyClipboard() != 0 && !SetClipboardData(CF_DIB, dib.0).is_null();
                if sent {
                    std::mem::forget(dib);
                }
                let closed = CloseClipboard() != 0;
                return if sent && closed {
                    Ok(())
                } else {
                    Err("No se pudo completar la copia.")
                };
            }
            if attempt < 5 {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
    Err("Portapapeles ocupado. Vuelve a pulsar Enter.")
}

#[test]
#[ignore = "Requiere escritorio interactivo. No altera el portapapeles."]
fn crop_matches_desktop() {
    use windows_sys::Win32::UI::HiDpi::*;
    // Esta prueba solo inspecciona el bloque local antes de entregarlo a Windows.
    unsafe {
        assert!(
            !SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null()
        );
        let frame = crate::capture::desktop().unwrap();
        let a = Area {
            l: 140,
            t: 160,
            r: 640,
            b: 460,
        };
        assert_prepared(&frame, a);
    }
}

#[cfg(test)]
pub fn assert_prepared(frame: &Frame, a: Area) {
    let dib = prepare(frame, a).unwrap();
    // Leer el bloque local, sin abrir el portapapeles de la sesión.
    unsafe {
        let p = GlobalLock(dib.0).cast::<BITMAPINFOHEADER>();
        assert!(!p.is_null());
        assert_eq!(((*p).biWidth, (*p).biHeight), (a.width(), a.height()));
        let line = a.width() as usize * 4;
        let bytes = std::slice::from_raw_parts(p.add(1).cast::<u8>(), line * a.height() as usize);
        for (row, y) in (a.t..a.b).rev().enumerate() {
            let start = (y as usize * frame.bounds.width as usize + a.l as usize) * 4;
            assert!(frame.pixels()[start..start + line] == bytes[row * line..row * line + line]);
        }
        GlobalUnlock(dib.0);
    }
}
