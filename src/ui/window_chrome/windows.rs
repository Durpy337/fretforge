//! Win32 caption integration for eframe's root HWND. Keeps the system window styles intact.

use std::{cell::Cell, rc::Rc};

use ::windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, ScreenToClient,
    },
    UI::{
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        Input::KeyboardAndMouse::{TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetClientRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT,
            HTMAXBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsIconic, IsZoomed, PostMessageW,
            SC_MAXIMIZE, SC_RESTORE, SIZE_MINIMIZED, SM_CXPADDEDBORDER, SM_CXSIZEFRAME,
            SM_CYSIZEFRAME, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
            SetWindowPos, WM_CANCELMODE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST,
            WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_SIZE,
            WM_SYSCOMMAND,
        },
    },
};
use eframe::egui::{Context, Rect, pos2};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

const SUBCLASS: usize = 1;

#[derive(Clone, Copy, Default)]
struct Regions {
    drag: Option<Rect>,
    maximize: Option<Rect>,
}

struct State {
    ctx: Context,
    regions: Cell<Regions>,
    alive: Cell<bool>,
    hover_maximize: Cell<bool>,
    pressed_maximize: Cell<bool>,
}

pub(super) struct Chrome {
    hwnd: HWND,
    state: Rc<State>,
}

impl Chrome {
    pub fn attach(context: &eframe::CreationContext<'_>) -> Option<Self> {
        if std::env::var_os("FRETFORGE_SYSTEM_TITLE_BAR").is_some() {
            return None;
        }
        let RawWindowHandle::Win32(handle) = context.window_handle().ok()?.as_raw() else {
            return None;
        };
        let hwnd = HWND(handle.hwnd.get() as _);
        let state = Rc::new(State {
            ctx: context.egui_ctx.clone(),
            regions: Cell::default(),
            alive: Cell::new(true),
            hover_maximize: Cell::default(),
            pressed_maximize: Cell::default(),
        });
        // SAFETY: eframe calls the constructor on the root HWND's UI thread. The subclass
        // holds one strong reference until removal or WM_NCDESTROY. A failed attach keeps the
        // original Winit frame, including its caption and system controls.
        unsafe {
            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client).ok()?;
            // eframe restores client dimensions before the hook is installed. Preserve that
            // size so the removed native frame does not get added again on every launch.
            let size = (!IsZoomed(hwnd).as_bool()).then_some((client.right, client.bottom));
            let data = Rc::into_raw(state.clone());
            if !SetWindowSubclass(hwnd, Some(subclass), SUBCLASS, data as usize).as_bool() {
                drop(Rc::from_raw(data));
                return None;
            }
            if let Err(error) = reframe(hwnd, size) {
                state.alive.set(false);
                if RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS).as_bool() {
                    drop(Rc::from_raw(data));
                }
                eprintln!(
                    "Could not integrate the Windows title bar: {error}. Using system decorations."
                );
                return None;
            }
        }
        Some(Self { hwnd, state })
    }

    pub fn regions(&self, drag: Option<Rect>, maximize: Option<Rect>, scale: f32) {
        let physical = |rect: Rect| Rect::from_min_max(rect.min * scale, rect.max * scale);
        self.state.regions.set(Regions {
            drag: drag.filter(Rect::is_positive).map(physical),
            maximize: maximize.map(physical),
        });
    }

    pub fn maximized(&self) -> bool {
        // SAFETY: WM_NCDESTROY clears alive before releasing the HWND.
        self.state.alive.get() && unsafe { IsZoomed(self.hwnd).as_bool() }
    }

    pub fn minimized(&self) -> bool {
        // SAFETY: Same-thread query guarded by the HWND lifetime.
        self.state.alive.get() && unsafe { IsIconic(self.hwnd).as_bool() }
    }

    pub fn maximize_hovered(&self) -> bool {
        self.state.hover_maximize.get()
    }
}

fn reframe(hwnd: HWND, size: Option<(i32, i32)>) -> ::windows::core::Result<()> {
    // SAFETY: The caller obtained this live HWND on its window thread. Position is left to Winit.
    unsafe {
        let base = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        let (width, height, flags) = size.map_or((0, 0, base | SWP_NOSIZE), |(w, h)| (w, h, base));
        SetWindowPos(hwnd, None, 0, 0, width, height, flags)
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: SetWindowSubclass supplies the live HWND and the retained Rc pointer. All state
    // is accessed on this window's UI thread. A local reference keeps it alive through reentry.
    unsafe {
        let data = data as *const State;
        Rc::increment_strong_count(data);
        let state = Rc::from_raw(data);
        if message == WM_NCDESTROY {
            state.alive.set(false);
            let _ = RemoveWindowSubclass(hwnd, Some(subclass), id);
            drop(Rc::from_raw(data));
        } else if state.alive.get() {
            match message {
                WM_NCCALCSIZE if lparam.0 != 0 => {
                    // Both forms put the proposed screen RECT first. Use the complete rect
                    // except when maximized, when the invisible resize frame can extend offscreen.
                    let client = &mut *(lparam.0 as *mut RECT);
                    if IsZoomed(hwnd).as_bool() {
                        let monitor = MonitorFromRect(client, MONITOR_DEFAULTTONEAREST);
                        let mut info = MONITORINFO {
                            cbSize: size_of::<MONITORINFO>() as u32,
                            ..Default::default()
                        };
                        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                            return DefSubclassProc(hwnd, message, wparam, lparam);
                        }
                        *client = info.rcWork;
                    }
                    return LRESULT(0);
                }
                WM_NCHITTEST => {
                    let mut client = RECT::default();
                    let mut point = screen_point(lparam);
                    if GetClientRect(hwnd, &mut client).is_ok()
                        && ScreenToClient(hwnd, &mut point).as_bool()
                    {
                        let frame = if IsZoomed(hwnd).as_bool() {
                            (0, 0)
                        } else {
                            frame_insets(hwnd)
                        };
                        return LRESULT(
                            hit_test(point, client, frame, state.regions.get()) as isize
                        );
                    }
                }
                WM_NCMOUSEMOVE => {
                    let hover = wparam.0 == HTMAXBUTTON as usize;
                    if state.hover_maximize.replace(hover) != hover {
                        state.ctx.request_repaint();
                        if hover {
                            let mut event = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE | TME_NONCLIENT,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut event);
                        } else {
                            state.pressed_maximize.set(false);
                        }
                    }
                }
                WM_NCLBUTTONDOWN if wparam.0 == HTMAXBUTTON as usize => {
                    // The Shell sees HTMAXBUTTON for Snap Layouts. FretForge owns the button
                    // artwork and dispatches a normal system command on release.
                    state.pressed_maximize.set(true);
                    return LRESULT(0);
                }
                WM_NCLBUTTONUP if state.pressed_maximize.replace(false) => {
                    if wparam.0 == HTMAXBUTTON as usize {
                        let command = if IsZoomed(hwnd).as_bool() {
                            SC_RESTORE
                        } else {
                            SC_MAXIMIZE
                        };
                        let _ = PostMessageW(
                            Some(hwnd),
                            WM_SYSCOMMAND,
                            WPARAM(command as usize),
                            lparam,
                        );
                        state.ctx.request_repaint();
                    }
                    return LRESULT(0);
                }
                WM_NCMOUSELEAVE | WM_CANCELMODE => {
                    if state.hover_maximize.replace(false) {
                        state.ctx.request_repaint();
                    }
                    state.pressed_maximize.set(false);
                }
                WM_SIZE if wparam.0 == SIZE_MINIMIZED as usize => state.ctx.request_repaint(),
                _ => {}
            }
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

fn screen_point(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam.0 as i16).into(),
        y: ((lparam.0 >> 16) as i16).into(),
    }
}

fn frame_insets(hwnd: HWND) -> (i32, i32) {
    // SAFETY: Called while the HWND is live inside its window callback.
    unsafe {
        let dpi = GetDpiForWindow(hwnd).max(96);
        let padding = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        (
            GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + padding,
            GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + padding,
        )
    }
}

fn hit_test(point: POINT, client: RECT, frame: (i32, i32), regions: Regions) -> u32 {
    let x = point.x;
    let y = point.y;
    if x < client.left || x >= client.right || y < client.top || y >= client.bottom {
        return HTCLIENT;
    }
    match (
        x < client.left + frame.0,
        x >= client.right - frame.0,
        y < client.top + frame.1,
        y >= client.bottom - frame.1,
    ) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => {
            let p = pos2(x as f32, y as f32);
            if regions.maximize.is_some_and(|r| r.contains(p)) {
                HTMAXBUTTON
            } else if regions.drag.is_some_and(|r| r.contains(p)) {
                HTCAPTION
            } else {
                HTCLIENT
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_hit_tests_leave_tabs_and_actions_in_the_client_area() {
        let client = RECT {
            left: 0,
            top: 0,
            right: 1200,
            bottom: 700,
        };
        let regions = Regions {
            drag: Some(Rect::from_min_max(pos2(680.0, 0.0), pos2(790.0, 52.0))),
            maximize: Some(Rect::from_min_max(pos2(1090.0, 8.0), pos2(1140.0, 46.0))),
        };
        let hit = |x, y, edge| hit_test(POINT { x, y }, client, edge, regions);
        assert_eq!(hit(200, 22, (10, 10)), HTCLIENT);
        assert_eq!(hit(710, 22, (10, 10)), HTCAPTION);
        assert_eq!(hit(1115, 22, (10, 10)), HTMAXBUTTON);
        assert_eq!(hit(1170, 22, (10, 10)), HTCLIENT);
        assert_eq!(hit(0, 0, (10, 10)), HTTOPLEFT);
        assert_eq!(hit(1198, 699, (10, 10)), HTBOTTOMRIGHT);
        assert_eq!(hit(710, 4, (10, 10)), HTTOP);
        assert_eq!(hit(710, 4, (0, 0)), HTCAPTION);
        assert_eq!(hit(1198, 699, (0, 0)), HTCLIENT);
    }

    #[test]
    fn screen_point_preserves_negative_monitor_coordinates() {
        let point = screen_point(LPARAM(((65536 - 50) << 16) | (65536 - 1600)));
        assert_eq!((point.x, point.y), (-1600, -50));
    }
}
