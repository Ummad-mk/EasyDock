pub(crate) fn hwnd_of(window: &gpui_kit::Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

/// Applies the embedded application icon (`IDI_ICON = 1`) from `EasyDock.exe` to a native HWND.
#[cfg(windows)]
pub(crate) fn apply_app_icon(window: &gpui_kit::Window) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadImageW, SendMessageW, WM_SETICON,
    };
    use windows::core::PCWSTR;

    let hwnd = hwnd_of(window);
    if hwnd == 0 {
        return;
    }
    unsafe {
        let Ok(hmod) = GetModuleHandleW(None) else { return };
        let res_id = PCWSTR(1usize as *const u16);
        let Ok(hicon) = LoadImageW(Some(hmod.into()), res_id, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED) else {
            return;
        };
        let lparam = LPARAM(hicon.0 as isize);
        let _ = SendMessageW(HWND(hwnd as *mut _), WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(lparam));
        let _ = SendMessageW(HWND(hwnd as *mut _), WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(lparam));
    }
}

#[cfg(not(windows))]
pub(crate) fn apply_app_icon(_window: &gpui_kit::Window) {}
