use std::ffi::CString;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd};

#[link(name = "fontconfig")]
extern "C" {
    fn FcConfigAppFontAddFile(config: *mut libc::c_void, path: *const u8) -> libc::c_int;
}

fn register(bytes: &[u8]) -> io::Result<File> {
    // Fontconfig and FreeType may reopen this path during rendering.
    let fd = unsafe { libc::memfd_create(c"mixer-font".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: memfd_create returned a new descriptor owned by this process.
    let mut file = unsafe { File::from_raw_fd(fd) };
    file.write_all(bytes)?;
    let path = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd())).unwrap();
    // NULL selects the current process configuration. The path is NUL terminated.
    if unsafe { FcConfigAppFontAddFile(std::ptr::null_mut(), path.as_bytes_with_nul().as_ptr()) }
        == 0
    {
        return Err(io::Error::other("Fontconfig rejected font"));
    }
    Ok(file)
}

pub fn load() -> Vec<File> {
    let fonts: [(&str, &[u8]); 3] = [
        ("Terminus", include_bytes!("../fonts/TerminusTTF.ttf")),
        (
            "Liberation Serif",
            include_bytes!("../fonts/LiberationSerif-Regular.ttf"),
        ),
        (
            "Noto Serif CJK JP",
            include_bytes!("../fonts/NotoSerifCJK-Medium.ttc"),
        ),
    ];
    fonts
        .into_iter()
        .filter_map(|(name, bytes)| register(bytes).map_err(|e| eprintln!("{name}: {e}")).ok())
        .collect()
}

#[test]
fn embedded_fonts() {
    assert_eq!(load().len(), 3);
}
