use crate::{capture::Frame, selection::Area};
use std::{
    ffi::OsString,
    fs, io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::GdiPlus as gd,
        Storage::FileSystem::MoveFileW,
        System::SystemInformation::GetLocalTime,
        UI::{Controls::Dialogs::*, Shell::*},
    },
    core::{GUID, w},
};

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}
fn path_from(buf: &[u16]) -> PathBuf {
    OsString::from_wide(&buf[..buf.iter().position(|&v| v == 0).unwrap_or(buf.len())]).into()
}
pub(super) fn name() -> String {
    let mut t = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    format!(
        "FaShot-{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}
pub fn folder() -> io::Result<PathBuf> {
    let mut buf = [0; MAX_PATH as usize];
    // SHGetFolderPathW escribe como máximo MAX_PATH caracteres.
    if unsafe {
        SHGetFolderPathW(
            null_mut(),
            CSIDL_MYPICTURES as i32,
            null_mut(),
            0,
            buf.as_mut_ptr(),
        )
    } != 0
    {
        return Err(io::Error::other("No se encontró la carpeta Imágenes."));
    }
    let dir = path_from(&buf).join("FaShot");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}
pub(super) fn choose(hwnd: HWND, stem: &str) -> io::Result<Option<PathBuf>> {
    let mut buf = vec![0u16; 32768];
    for (dst, c) in buf.iter_mut().zip(format!("{stem}.png").encode_utf16()) {
        *dst = c
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as _,
        hwndOwner: hwnd,
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as _,
        lpstrFilter: w!("Imagen PNG (*.png)\0*.png\0"),
        lpstrDefExt: w!("png"),
        lpstrTitle: w!("Guardar captura"),
        nFilterIndex: 1,
        Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    // El búfer vive durante toda la llamada modal.
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        return if unsafe { CommDlgExtendedError() } == 0 {
            Ok(None)
        } else {
            Err(io::Error::other("No se pudo abrir Guardar como."))
        };
    }
    let path = path_from(&buf);
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        return Err(io::Error::other("El nombre debe terminar en .png."));
    }
    Ok(Some(path))
}

struct Session(usize);
impl Session {
    fn open() -> io::Result<Self> {
        let input = gd::GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        let mut token = 0;
        if unsafe { gd::GdiplusStartup(&mut token, &input, null_mut()) } != 0 {
            return Err(io::Error::other("No se pudo iniciar GDI+."));
        }
        Ok(Self(token))
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe { gd::GdiplusShutdown(self.0) }
    }
}

fn encode(path: &Path, pixels: &[u8], width: i32, a: Area) -> io::Result<()> {
    const PNG: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
    const RGB32: i32 = 0x0002_2009;
    let stride = width
        .checked_mul(4)
        .filter(|&s| s > 0)
        .ok_or_else(|| io::Error::other("Ancho no válido."))?;
    if !a.valid()
        || a.l < 0
        || a.t < 0
        || a.r > width
        || a.b as usize > pixels.len() / stride as usize
    {
        return Err(io::Error::other("Selección fuera de la imagen."));
    }
    let _session = Session::open()?;
    let path = wide(path);
    let mut bitmap = null_mut();
    let offset = a.t as usize * stride as usize + a.l as usize * 4;
    // La DIB original permanece viva hasta DisposeImage. GDI+ lee BGRX
    // con el paso original y descarta el byte reservado, sin copiar el recorte.
    unsafe {
        if gd::GdipCreateBitmapFromScan0(
            a.width(),
            a.height(),
            stride,
            RGB32,
            pixels[offset..].as_ptr(),
            &mut bitmap,
        ) != 0
        {
            return Err(io::Error::other("No se pudo preparar el recorte."));
        }
        let status = gd::GdipSaveImageToFile(bitmap.cast(), path.as_ptr(), &PNG, null());
        gd::GdipDisposeImage(bitmap.cast());
        if status != 0 {
            return Err(io::Error::other(
                "No se pudo escribir el PNG. Comprueba el espacio y los permisos.",
            ));
        }
    }
    Ok(())
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn write(dest: &Path, quick: bool, pixels: &[u8], width: i32, a: Area) -> io::Result<PathBuf> {
    // Codificar junto al destino para preservar cualquier archivo anterior si falla.
    let path = dest.with_file_name(format!(
        ".fashot-{}-{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::File::create_new(&path)?;
    let tmp = Temp(path);
    encode(&tmp.0, pixels, width, a)?;
    if !quick {
        fs::rename(&tmp.0, dest)?;
        return Ok(dest.into());
    }
    let from = wide(&tmp.0);
    for i in 0..10000 {
        let candidate = if i == 0 {
            dest.to_owned()
        } else {
            dest.with_file_name(format!(
                "{} ({i}).png",
                dest.file_stem().unwrap_or_default().to_string_lossy()
            ))
        };
        // MoveFileW nunca reemplaza un destino existente.
        if unsafe { MoveFileW(from.as_ptr(), wide(&candidate).as_ptr()) } != 0 {
            return Ok(candidate);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::AlreadyExists {
            return Err(e);
        }
    }
    Err(io::Error::other("No hay nombres disponibles."))
}

pub fn destination(hwnd: HWND, quick: bool) -> io::Result<Option<PathBuf>> {
    let stem = name();
    let dest = if quick {
        folder()?.join(format!("{stem}.png"))
    } else if let Some(path) = crate::dialog::choose(hwnd)? {
        path
    } else {
        return Ok(None);
    };
    Ok(Some(dest))
}
pub fn save(dest: &Path, frame: &Frame, a: Area, quick: bool) -> io::Result<()> {
    write(dest, quick, frame.pixels(), frame.bounds.width, a)?;
    Ok(())
}

#[test]
fn png_roundtrip() {
    let dir = std::env::temp_dir().join(format!("FaShot-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("prueba á.png");
    let mut pixels = [0u8; 48];
    pixels[20..28].copy_from_slice(&[0, 0, 255, 0, 0, 255, 0, 0]);
    pixels[36..44].copy_from_slice(&[255, 0, 0, 0, 255, 255, 255, 0]);
    let area = Area {
        l: 1,
        t: 1,
        r: 3,
        b: 3,
    };
    fs::write(&path, b"original").unwrap();
    let second = write(&path, true, &pixels, 4, area).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"original");
    assert!(write(&path, false, &pixels, 4, Area::default()).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"original");
    write(&path, false, &pixels, 4, area).unwrap();
    assert_eq!(fs::read(&second).unwrap(), fs::read(&path).unwrap());
    assert_eq!(&fs::read(&path).unwrap()[..8], b"\x89PNG\r\n\x1a\n");
    let _session = Session::open().unwrap();
    // Decodificar independientemente de la DIB y comprobar el canal alfa.
    unsafe {
        let mut image = null_mut();
        assert_eq!(
            gd::GdipCreateBitmapFromFile(wide(&path).as_ptr(), &mut image),
            0
        );
        let mut w = 0;
        let mut h = 0;
        assert_eq!(gd::GdipGetImageWidth(image.cast(), &mut w), 0);
        assert_eq!(gd::GdipGetImageHeight(image.cast(), &mut h), 0);
        assert_eq!((w, h), (2, 2));
        for (x, y, expected) in [
            (0, 0, 0xffff0000),
            (1, 0, 0xff00ff00),
            (0, 1, 0xff0000ff),
            (1, 1, 0xffffffff),
        ] {
            let mut color = 0;
            assert_eq!(gd::GdipBitmapGetPixel(image, x, y, &mut color), 0);
            assert_eq!(color, expected);
        }
        gd::GdipDisposeImage(image.cast());
    }
    fs::remove_file(path).unwrap();
    fs::remove_file(second).unwrap();
    fs::remove_dir(dir).unwrap();
}
