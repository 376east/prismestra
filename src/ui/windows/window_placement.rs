use std::{mem::size_of, ptr::null_mut};

use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
        MonitorFromWindow,
    },
    UI::WindowsAndMessaging::{
        GetWindowRect, IsIconic, IsZoomed, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
    },
};

pub(super) fn work_area(monitor: HMONITOR) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0
        && info.rcWork.left < info.rcWork.right
        && info.rcWork.top < info.rcWork.bottom)
        .then_some(info.rcWork)
}

fn fit(rect: RECT, work: RECT) -> RECT {
    let width = (rect.right - rect.left).min(work.right - work.left);
    let height = (rect.bottom - rect.top).min(work.bottom - work.top);
    let left = rect.left.clamp(work.left, work.right - width);
    let top = rect.top.clamp(work.top, work.bottom - height);
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

fn edges(rect: RECT) -> [i32; 4] {
    [rect.left, rect.top, rect.right, rect.bottom]
}

fn set_rect(hwnd: HWND, rect: RECT) {
    unsafe {
        SetWindowPos(
            hwnd,
            null_mut(),
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

pub(super) fn fit_current(hwnd: HWND) {
    if unsafe { IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 } {
        return;
    }
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let Some(work) = work_area(monitor) else {
        return;
    };
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
        let fitted = fit(rect, work);
        if edges(fitted) != edges(rect) {
            set_rect(hwnd, fitted);
        }
    }
}

pub(super) fn apply_dpi_rect(hwnd: HWND, suggested: RECT) {
    let mut rect = suggested;
    if unsafe { IsIconic(hwnd) == 0 && IsZoomed(hwnd) == 0 } {
        // The current HWND can still be on the source display during WM_DPICHANGED.
        let monitor = unsafe { MonitorFromRect(&suggested, MONITOR_DEFAULTTONEAREST) };
        if let Some(work) = work_area(monitor) {
            rect = fit(suggested, work);
        }
    }
    set_rect(hwnd, rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn keeps_default_client_at_125_percent_and_fits_outer_frame_at_150_percent() {
        // First-open outer frames and work areas from the 1920×1080 audit.
        assert_eq!(
            edges(fit(rect(64, 64, 1482, 1061), rect(0, 0, 1920, 1030))),
            [64, 33, 1482, 1030]
        );
        assert_eq!(
            edges(fit(rect(114, 0, 1816, 1106), rect(0, 0, 1920, 1020))),
            [114, 0, 1816, 1020]
        );
    }

    #[test]
    fn fits_destination_with_negative_coordinates_and_side_taskbar() {
        let work = rect(-1220, -160, 0, 560);
        let suggested = rect(-1300, -210, 120, 470);
        assert_eq!(edges(fit(suggested, work)), [-1220, -160, 0, 520]);
        let contained = rect(-1010, -140, -250, 540);
        assert_eq!(edges(fit(contained, work)), edges(contained));
    }

    #[test]
    fn clamps_an_owned_win32_window_using_the_host_work_area() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_OVERLAPPEDWINDOW,
        };
        use windows_sys::core::w;

        let host = unsafe { MonitorFromWindow(null_mut(), MONITOR_DEFAULTTONEAREST) };
        let work = work_area(host).expect("work area");
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                w!("Prismestra placement test"),
                WS_OVERLAPPEDWINDOW,
                work.left,
                work.top,
                work.right - work.left + 100,
                work.bottom - work.top + 100,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let mut before = RECT::default();
        let before_ok = unsafe { GetWindowRect(hwnd, &mut before) };
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let expected = fit(before, work_area(monitor).unwrap());
        fit_current(hwnd);
        let mut after = RECT::default();
        let after_ok = unsafe { GetWindowRect(hwnd, &mut after) };
        unsafe { DestroyWindow(hwnd) };
        assert_ne!(before_ok, 0);
        assert_ne!(after_ok, 0);
        assert_ne!(edges(before), edges(expected));
        assert_eq!(edges(after), edges(expected));
        println!(
            "work={:?} before={:?} after={:?}",
            edges(work_area(monitor).unwrap()),
            edges(before),
            edges(after)
        );
    }
}
