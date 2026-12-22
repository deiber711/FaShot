use std::ptr::{self, null_mut};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

#[derive(Debug, PartialEq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Bounds {
    fn header(&self) -> Result<BITMAPINFOHEADER, &'static str> {
        let Self { width, height, .. } = *self;
        if width <= 0
            || height <= 0
            || i64::from(width) * i64::from(height) > i64::from(u32::MAX / 4)
        {
            return Err("Dimensiones del escritorio no válidas o demasiado grandes.");
        }
        Ok(BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // Primera fila arriba, BGRX sin relleno entre filas.
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        })
    }
}

struct Screen(HDC);
struct MemoryDc(HDC);
pub struct Frame {
    bitmap: HBITMAP,
    bits: *const u8,
    pub bounds: Bounds,
}

impl Drop for Screen {
    fn drop(&mut self) {
        // GetDC(NULL) requiere ReleaseDC en el mismo hilo.
        unsafe {
            ReleaseDC(null_mut(), self.0);
        }
    }
}
impl Drop for MemoryDc {
    fn drop(&mut self) {
        // El DC compatible es privado y se destruye antes de entregar el bitmap.
        unsafe {
            DeleteDC(self.0);
        }
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        // El DC de dibujo se libera antes que el bitmap.
        if !self.bitmap.is_null() {
            unsafe {
                DeleteObject(self.bitmap);
            }
        }
    }
}

impl Frame {
    pub fn allocate(bounds: Bounds) -> Result<Self, &'static str> {
        // DIB de memoria privada. El identificador se libera también si falla la preparación.
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: bounds.header()?,
                ..Default::default()
            };
            let mut bits = ptr::null_mut();
            let bitmap =
                CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                return Err("No se pudo reservar memoria para la captura.");
            }
            let frame = Frame {
                bitmap,
                bounds,
                bits: bits.cast(),
            };
            if bits.is_null() {
                return Err("Imagen sin datos.");
            }

            Ok(frame)
        }
    }
    pub fn pixels_mut(&mut self) -> &mut [u8] {
        // El editor sincroniza GDI antes del acceso exclusivo de CPU.
        unsafe {
            std::slice::from_raw_parts_mut(
                self.bits.cast_mut(),
                self.bounds.width as usize * self.bounds.height as usize * 4,
            )
        }
    }
    pub fn handle(&self) -> HBITMAP {
        self.bitmap
    }
    pub fn pixels(&self) -> &[u8] {
        // DIB de 32 bits sincronizada por GdiFlush.
        unsafe {
            std::slice::from_raw_parts(
                self.bits,
                self.bounds.width as usize * self.bounds.height as usize * 4,
            )
        }
    }
}

pub fn desktop() -> Result<Frame, &'static str> {
    // El proceso configura PerMonitorV2 antes de crear ventanas. Consultamos
    // los límites en cada captura por si se ha conectado o movido un monitor.
    unsafe {
        if GetAwarenessFromDpiAwarenessContext(GetThreadDpiAwarenessContext())
            != DPI_AWARENESS_PER_MONITOR_AWARE
        {
            return Err("No se pudo obtener la escala física de las pantallas.");
        }
        let bounds = Bounds {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        };
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return Err("No se pudo acceder al escritorio.");
        }
        let screen = Screen(screen);
        let frame = Frame::allocate(bounds)?;
        let bitmap = frame.bitmap;
        let dc = CreateCompatibleDC(screen.0);
        if dc.is_null() {
            return Err("No se pudo crear el contexto de captura.");
        }
        let dc = MemoryDc(dc);
        let previous = SelectObject(dc.0, bitmap);
        if previous.is_null() {
            return Err("No se pudo preparar la imagen.");
        }
        let b = &frame.bounds;
        let copied = BitBlt(
            dc.0,
            0,
            0,
            b.width,
            b.height,
            screen.0,
            b.x,
            b.y,
            SRCCOPY | CAPTUREBLT,
        );
        let restored = SelectObject(dc.0, previous);
        if GdiFlush() == 0 || copied == 0 || restored.is_null() {
            return Err("Windows no pudo completar la captura.");
        }
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bounds(width: i32, height: i32) -> Bounds {
        Bounds {
            x: -1920,
            y: -100,
            width,
            height,
        }
    }
    #[test]
    fn native_layout() {
        for (w, h) in [
            (1366, 768),
            (1920, 1080),
            (3840, 2160),
            (7680, 4320),
            (5760, 2260),
        ] {
            let header = bounds(w, h).header().unwrap();
            assert_eq!(
                (header.biWidth, header.biHeight, header.biBitCount),
                (w, -h, 32)
            );
        }
    }
    #[test]
    fn reject_invalid_sizes() {
        for (w, h) in [
            (0, 1),
            (1, -1),
            (1, i32::MIN),
            (32768, 32768),
            (i32::MAX, i32::MAX),
        ] {
            assert!(bounds(w, h).header().is_err());
        }
    }

    #[test]
    #[ignore = "Requiere escritorio interactivo. No guarda ni publica imágenes."]
    fn benchmark_desktop() {
        use std::time::Instant;
        use windows_sys::Win32::System::Threading::*;
        // Solo se utiliza en este hilo de prueba, que termina al salir.
        unsafe {
            assert!(
                !SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null()
            );
            let frame = desktop().unwrap();
            let mut dib = DIBSECTION::default();
            let size = size_of::<DIBSECTION>() as i32;
            assert_eq!(
                GetObjectW(frame.handle(), size, (&raw mut dib).cast()),
                size
            );
            assert_eq!(dib.dsBm.bmWidthBytes, frame.bounds.width * 4);
            assert_eq!(dib.dsBm.bmHeight, frame.bounds.height);
            assert!(!dib.dsBm.bmBits.is_null());
            let bytes = std::slice::from_raw_parts(
                dib.dsBm.bmBits.cast::<u8>(),
                (dib.dsBm.bmWidthBytes as usize) * dib.dsBm.bmHeight as usize,
            );
            println!(
                "{:?}, contenido variable: {}",
                frame.bounds,
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[..3] != bytes[..3])
            );
            drop(frame);
            let count = || GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);
            let before = count();
            let mut samples = Vec::with_capacity(1000);
            for _ in 0..1000 {
                let start = Instant::now();
                let image = desktop().unwrap();
                samples.push(start.elapsed());
                drop(image);
            }
            samples.sort_unstable();
            let after = count();
            println!(
                "1000 capturas p50 {:?}, p95 {:?}, GDI {} -> {}",
                samples[499], samples[949], before, after
            );
            assert_eq!(before, after);
        }
    }
}
