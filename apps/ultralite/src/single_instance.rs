#[cfg(windows)]
pub struct Guard(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for Guard {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(windows)]
pub fn acquire(title: &str) -> std::io::Result<Option<Guard>> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow},
    };

    let name: Vec<u16> = std::ffi::OsStr::new("Local\\SteamUltraLite-single-instance")
        .encode_wide().chain(Some(0)).collect();
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() { return Err(std::io::Error::last_os_error()); }
    let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let guard = Guard(handle);
    if !exists { return Ok(Some(guard)); }

    let title: Vec<u16> = std::ffi::OsStr::new(title).encode_wide().chain(Some(0)).collect();
    for _ in 0..20 {
        let window = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
        if !window.is_null() {
            unsafe { ShowWindow(window, SW_RESTORE); SetForegroundWindow(window); }
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(None)
}

#[cfg(not(windows))]
pub fn acquire(_title: &str) -> std::io::Result<Option<()>> { Ok(Some(())) }
