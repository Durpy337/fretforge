//! A small click-through window that shows the logo with real transparency, before eframe has a
//! window or a graphics context. It lives on its own thread, so loading cannot freeze it.
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use ::windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, SIZE as Extent},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
            CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
            GetMonitorInfoW, HBITMAP, HDC, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
            SelectObject,
        },
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
                SetProcessDpiAwarenessContext,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, GetCursorPos, HWND_TOPMOST, MSG,
                PM_REMOVE, PeekMessageW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
                SetWindowPos, ULW_ALPHA, UpdateLayeredWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::w,
};

use super::{Artwork, Motion, State};

const FRAME: Duration = Duration::from_millis(15);
/// The logo never outstays a stuck start.
const LIMIT: Duration = Duration::from_secs(30);

pub(super) fn show(state: Arc<Mutex<State>>) -> bool {
    // SAFETY: No window exists yet, which is when this process-wide setting must be made. Winit
    // makes the same request later and accepts that it is already in place. Creating a window
    // first without it would leave the main window blurry on scaled displays.
    if unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.is_err()
    {
        return false;
    }
    std::thread::Builder::new()
        .name("splash".into())
        .spawn(move || {
            if let Err(error) = run(&state) {
                eprintln!("Could not show the startup logo: {error}");
            }
        })
        .is_ok()
}

fn run(state: &Mutex<State>) -> ::windows::core::Result<()> {
    let mut place = POINT::default();
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut unused) = (96, 96);
    // SAFETY: Every pointer is a live local of the type the call expects.
    unsafe {
        // Without a cursor position, the point falls on the main display.
        let _ = GetCursorPos(&mut place);
        let handle = MonitorFromPoint(place, MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(handle, &mut monitor).ok()?;
        GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused)?;
    }
    let art = Artwork::new(dpi as f32 / 96.0);
    let side = art.side as i32;
    let area = monitor.rcWork;
    let corner = POINT {
        x: (area.left + area.right - side) / 2,
        y: (area.top + area.bottom - side) / 2,
    };
    let mut layer = Layer::new(side, corner)?;
    let started = Instant::now();
    let mut last = started;
    let mut motion = Motion::START;
    let mut drawn = None;
    loop {
        layer.pump();
        let Some(now) = state.lock().ok().map(|state| *state) else {
            break;
        };
        let elapsed = last.elapsed().as_secs_f32();
        last = Instant::now();
        if !motion.step(&now, elapsed) || started.elapsed() > LIMIT {
            break;
        }
        // The glow has fewer visible steps than frames, so most waiting frames draw nothing.
        let look = (now.colors, (motion.glow * 250.0) as u8);
        let opacity = (motion.opacity * 255.0) as u8;
        if drawn != Some((look, opacity)) {
            if drawn.is_none_or(|(shown, _)| shown != look) {
                art.paint(layer.pixels(), now.colors, motion.glow);
            }
            layer.present(opacity)?;
            drawn = Some((look, opacity));
        }
        std::thread::sleep(FRAME);
    }
    Ok(())
}

/// A transparent window and the bitmap it shows. Used only by the thread that created it.
struct Layer {
    hwnd: HWND,
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    side: i32,
    corner: POINT,
    shown: bool,
}

impl Layer {
    fn new(side: i32, corner: POINT) -> ::windows::core::Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                // Negative height stores the top row first.
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut layer = Self {
            hwnd: HWND::default(),
            dc: HDC::default(),
            bitmap: HBITMAP::default(),
            bits: std::ptr::null_mut(),
            side,
            corner,
            shown: false,
        };
        // SAFETY: The built-in STATIC class needs no registration. Each handle is stored as soon
        // as it exists, so Drop releases whatever was created if a later call fails.
        unsafe {
            layer.hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                corner.x,
                corner.y,
                side,
                side,
                None,
                None,
                None,
                None,
            )?;
            layer.dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            layer.bitmap =
                CreateDIBSection(Some(layer.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            layer.bits = bits.cast();
            SelectObject(layer.dc, layer.bitmap.into());
        }
        Ok(layer)
    }

    fn pixels(&mut self) -> &mut [u8] {
        let length = self.side as usize * self.side as usize * 4;
        // SAFETY: CreateDIBSection succeeded with this size at 4 bytes per pixel, the bitmap lives
        // as long as self, and the mutable borrow prevents any other access.
        unsafe { std::slice::from_raw_parts_mut(self.bits, length) }
    }

    fn present(&mut self, opacity: u8) -> ::windows::core::Result<()> {
        let extent = Extent {
            cx: self.side,
            cy: self.side,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: The window, device context and locals are all live, and belong to this thread.
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&self.corner),
                Some(&extent),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
            if !self.shown {
                self.shown = true;
                // ShowWindow would use up the launch mode a shortcut asks for, such as minimized,
                // which belongs to the main window.
                SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                )?;
            }
        }
        Ok(())
    }

    fn pump(&self) {
        let mut message = MSG::default();
        // SAFETY: Handles only messages for this thread's own window.
        unsafe {
            while PeekMessageW(&mut message, Some(self.hwnd), 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        // SAFETY: Runs on the creating thread. Deleting the device context first releases the
        // bitmap it holds. Handles that were never created are skipped.
        unsafe {
            if !self.hwnd.is_invalid() {
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.dc.is_invalid() {
                let _ = DeleteDC(self.dc);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap.into());
            }
        }
    }
}
