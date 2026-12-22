use std::{os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::{
    Win32::{Foundation::*, System::Registry::*},
    core::w,
};

const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("FaShot");

fn command(path: &Path) -> Vec<u16> {
    [34].into_iter()
        .chain(path.as_os_str().encode_wide())
        .chain([34, 0])
        .collect()
}

pub fn setting(toggle: bool) -> Result<bool, ()> {
    let cmd = command(&std::env::current_exe().map_err(|_| ())?);
    let mut buf = [0u16; 261];
    let mut size = size_of_val(&buf) as u32;
    // Windows recibe longitudes en bytes. Solo modificamos una entrada propia.
    unsafe {
        let enabled = match RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        ) {
            ERROR_FILE_NOT_FOUND => false,
            ERROR_SUCCESS if buf.get(..size as usize / 2) == Some(cmd.as_slice()) => true,
            _ => return Err(()),
        };
        if !toggle {
            return Ok(enabled);
        }
        let status = if enabled {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME)
        } else if cmd.len() <= 261 {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ,
                cmd.as_ptr().cast(),
                (cmd.len() * 2) as u32,
            )
        } else {
            return Err(());
        };
        if status == ERROR_SUCCESS {
            Ok(!enabled)
        } else {
            Err(())
        }
    }
}

#[test]
fn quoted_unicode_path() {
    assert_eq!(
        command(Path::new(r"C:\Mi aplicación\FaShot.exe")),
        "\"C:\\Mi aplicación\\FaShot.exe\"\0"
            .encode_utf16()
            .collect::<Vec<_>>()
    );
}
