use std::io;

#[cfg(unix)]
pub struct Raw(libc::termios);

#[cfg(unix)]
impl Raw {
    pub fn enter() -> io::Result<Self> {
        unsafe {
            let mut original = std::mem::zeroed();
            if libc::tcgetattr(libc::STDIN_FILENO, &mut original) != 0 {
                return Err(io::Error::last_os_error());
            }
            let mut raw = original;
            libc::cfmakeraw(&mut raw);
            raw.c_cc[libc::VMIN] = 1;
            if libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &raw) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(original))
        }
    }
}

#[cfg(unix)]
impl Drop for Raw {
    fn drop(&mut self) {
        unsafe {
            libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &self.0);
        }
    }
}

#[cfg(unix)]
pub fn size() -> (usize, usize) {
    unsafe {
        let mut size: libc::winsize = std::mem::zeroed();
        if libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut size) == 0
            && size.ws_row > 0
            && size.ws_col > 0
        {
            return (size.ws_col.into(), size.ws_row.into());
        }
    }
    (80, 24)
}

#[cfg(windows)]
mod windows {
    use super::*;
    type Handle = *mut std::ffi::c_void;
    #[repr(C)]
    struct Coord {
        x: i16,
        y: i16,
    }
    #[repr(C)]
    struct Rect {
        l: i16,
        t: i16,
        r: i16,
        b: i16,
    }
    #[repr(C)]
    struct Info {
        size: Coord,
        cursor: Coord,
        attr: u16,
        window: Rect,
        max: Coord,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> Handle;
        fn GetConsoleMode(handle: Handle, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: Handle, mode: u32) -> i32;
        fn GetConsoleScreenBufferInfo(handle: Handle, info: *mut Info) -> i32;
    }
    pub struct Raw {
        handles: [(Handle, u32); 2],
    }
    impl Raw {
        pub fn enter() -> io::Result<Self> {
            unsafe {
                let input = GetStdHandle(-10i32 as u32);
                let output = GetStdHandle(-11i32 as u32);
                let mut im = 0;
                let mut om = 0;
                if GetConsoleMode(input, &mut im) == 0 || GetConsoleMode(output, &mut om) == 0 {
                    return Err(io::Error::last_os_error());
                }
                let raw = Self {
                    handles: [(input, im), (output, om)],
                };
                if SetConsoleMode(input, (im & !0x7) | 0x200) == 0
                    || SetConsoleMode(output, om | 0x5) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(raw)
            }
        }
    }
    impl Drop for Raw {
        fn drop(&mut self) {
            for (handle, mode) in self.handles {
                unsafe {
                    SetConsoleMode(handle, mode);
                }
            }
        }
    }
    pub fn size() -> (usize, usize) {
        unsafe {
            let mut info = std::mem::zeroed::<Info>();
            if GetConsoleScreenBufferInfo(GetStdHandle(-11i32 as u32), &mut info) != 0 {
                return (
                    (info.window.r - info.window.l + 1) as usize,
                    (info.window.b - info.window.t + 1) as usize,
                );
            }
        }
        (80, 24)
    }
}
#[cfg(windows)]
pub use windows::{Raw, size};
