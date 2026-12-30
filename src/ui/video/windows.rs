//! STA-only WebView2 child controller. Each navigation is a new, local player page.
use std::{
    cell::{Cell, RefCell},
    os::windows::ffi::OsStrExt,
    path::PathBuf,
    rc::{Rc, Weak},
    sync::OnceLock,
};

use eframe::egui::{Context, OpenUrl};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::time::Instant;
use uuid::Uuid;
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    DownloadStartingEventHandler, Microsoft::Web::WebView2::Win32::*,
    MoveFocusRequestedEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, ProcessFailedEventHandler, SetPermissionStateCompletedHandler,
    WebMessageReceivedEventHandler, WebResourceRequestedEventHandler, take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_OUTOFMEMORY, ERROR_FILE_NOT_FOUND, HWND, RECT},
        Storage::Packaging::Appx::GetCurrentPackageFullName,
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize, IStream},
        UI::{
            Input::KeyboardAndMouse::{GetFocus, SetFocus},
            Shell::{SHCreateMemStream, SetCurrentProcessExplicitAppUserModelID},
            WindowsAndMessaging::IsChild,
        },
    },
    core::{BOOL, Error, HSTRING, Interface, PCWSTR, PWSTR, Result},
};

use super::{
    Bounds, StartError,
    bridge::{Command, Request, State, Status, View},
    capture::Message,
    trace::{ProjectionTrace, SessionTrace, TraceLog},
    watch_url,
};
use fretforge::recording::normalize_youtube_id;

const APP_ID: &str = "fretforge.desktop";
static IDENTITY: OnceLock<Option<String>> = OnceLock::new();

pub(crate) fn identify_process() {
    IDENTITY.get_or_init(|| {
        let mut package = [0u16; 256];
        let mut length = package.len() as u32;
        // SAFETY: the buffer and length remain valid for the synchronous Win32 call.
        let result =
            unsafe { GetCurrentPackageFullName(&mut length, Some(PWSTR(package.as_mut_ptr()))) };
        if result.is_ok() {
            let name = String::from_utf16(package.get(..length.checked_sub(1)? as usize)?).ok()?;
            let (name, _) = name.split_once('_')?;
            let name = name.to_ascii_lowercase();
            return valid_origin_host(&name).then_some(name);
        }
        // SAFETY: passed a terminated application ID owned by this application.
        unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID)) }.ok()?;
        Some(APP_ID.to_owned())
    });
}

fn valid_origin_host(name: &str) -> bool {
    !name.is_empty()
        && name.split('.').all(|part| {
            !part.starts_with('-')
                && !part.ends_with('-')
                && !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
}

#[derive(Default)]
pub(super) struct Runtime {
    // A canceled async callback may still be queued by the system.
    pending: Weak<()>,
    sta: Option<Apartment>,
    trace: Option<(PathBuf, TraceLog)>,
    trace_initialized: bool,
    pub(super) trace_error: Option<String>,
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balances successful CoInitializeEx on the eframe thread.
        unsafe { CoUninitialize() }
    }
}

pub(super) struct Host {
    inner: Rc<Inner>,
}

struct Inner {
    parent: HWND,
    controller: RefCell<Option<ICoreWebView2Controller>>,
    state: RefCell<State>,
    context: Context,
    bounds: Cell<Bounds>,
    visible: Cell<bool>,
}

impl Inner {
    fn fail(&self) {
        self.state.borrow_mut().host_failed();
        self.context.request_repaint();
    }
}

impl Runtime {
    pub(super) fn trace_path(&mut self) -> Option<&std::path::Path> {
        if !self.trace_initialized {
            self.trace_initialized = true;
            if let Some(path) = std::env::var_os("FRETFORGE_SYNC_TRACE") {
                self.set_trace(Some(path.into()), None);
            }
        }
        self.trace.as_ref().map(|(path, _)| path.as_path())
    }

    pub(super) fn toggle_trace(&mut self, enabled: bool, host: Option<&Host>) {
        if !enabled {
            self.set_trace(None, host);
            return;
        }
        let path = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| std::io::Error::other("Local App Data is unavailable"))
            .and_then(|local| {
                let folder = local.join("FretForge").join("Diagnostics");
                std::fs::create_dir_all(&folder)?;
                Ok(folder.join(format!("{}.sync-trace.jsonl", Uuid::new_v4())))
            });
        match path {
            Ok(path) => self.set_trace(Some(path), host),
            Err(error) => self.trace_error = Some(error.to_string()),
        }
    }

    fn set_trace(&mut self, path: Option<PathBuf>, host: Option<&Host>) {
        self.trace_error = None;
        self.trace = path.and_then(|path| match TraceLog::open(&path) {
            Ok(log) => Some((path, log)),
            Err(error) => {
                self.trace_error = Some(error.to_string());
                None
            }
        });
        if let Some(host) = host {
            let mut state = host.inner.state.borrow_mut();
            state.trace = self.session_trace(state.session);
        }
    }

    fn session_trace(&self, session: Uuid) -> Option<SessionTrace> {
        self.trace
            .as_ref()
            .map(|(_, log)| SessionTrace::new(log.clone(), session))
    }

    pub(super) fn open(
        &mut self,
        window: &impl HasWindowHandle,
        context: &Context,
        bounds: Bounds,
        id: &str,
        start: u64,
    ) -> std::result::Result<Host, StartError> {
        let raw = window.window_handle().map_err(|_| StartError::Host)?;
        let RawWindowHandle::Win32(window) = raw.as_raw() else {
            return Err(StartError::Host);
        };
        let parent = HWND(window.hwnd.get() as *mut _);
        let id = normalize_youtube_id(id).map_err(|_| StartError::Host)?;
        let identity = IDENTITY
            .get()
            .and_then(Option::as_deref)
            .ok_or(StartError::Identity)?;
        if self.pending.strong_count() != 0 {
            return Err(StartError::Busy);
        }

        if self.sta.is_none() {
            // SAFETY: all setup, callbacks and controller access occur on this UI thread.
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
                .ok()
                .map_err(|_| StartError::Host)?;
            self.sta = Some(Apartment);
        }
        let version = returned_text(512, |value| {
            // SAFETY: asks the loader for an installed runtime, with a valid output slot.
            unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), value) }
        });
        match version {
            Ok(Some(version)) if !version.is_empty() => {}
            Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => {
                return Err(StartError::RuntimeMissing);
            }
            Err(_) => return Err(StartError::Host),
            _ => return Err(StartError::RuntimeMissing),
        }
        let profile = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(StartError::Host)?)
            .join("FretForge")
            .join("YouTubeWebView2");
        let profile = HSTRING::from_wide(&profile.as_os_str().encode_wide().collect::<Vec<_>>());
        let session = Uuid::new_v4();
        let page = Page {
            filter: format!("https://{identity}/*"),
            url: format!("https://{identity}/player/{session}"),
            html: include_str!("player.html")
                .replace("__SESSION__", &session.to_string())
                .replace("__VIDEO__", &id)
                .replace("__START__", &(start / 1000).to_string()),
            csp: format!(
                "default-src 'none'; script-src 'nonce-{session}' https://www.youtube.com/iframe_api https://www.youtube.com/s/player/; style-src 'nonce-{session}'; frame-src https://www.youtube.com; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
            ),
        };
        let mut state = State::new(session, id);
        self.trace_path();
        state.trace = self.session_trace(session);
        let inner = Rc::new(Inner {
            parent,
            controller: RefCell::new(None),
            state: RefCell::new(state),
            context: context.clone(),
            bounds: Cell::new(bounds),
            visible: Cell::new(true),
        });
        let pending = Rc::new(());
        self.pending = Rc::downgrade(&pending);
        let weak = Rc::downgrade(&inner);
        let callback = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |result, environment| {
                if let Some(inner) = weak.upgrade()
                    && result
                        .and_then(|()| present(environment))
                        .and_then(|environment| {
                            create_controller(environment, parent, weak, page, pending)
                        })
                        .is_err()
                {
                    inner.fail();
                }
                Ok(())
            },
        ));
        // SAFETY: null selects the installed runtime; callback and input are valid for the COM call.
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &profile, None, &callback)
        }
        .map_err(|_| StartError::Host)?;
        Ok(Host { inner })
    }
}

struct Page {
    filter: String,
    url: String,
    html: String,
    csp: String,
}

fn present<T>(value: Option<T>) -> Result<T> {
    value.ok_or_else(|| Error::from_hresult(E_FAIL))
}

fn create_controller(
    environment: ICoreWebView2Environment,
    parent: HWND,
    inner: Weak<Inner>,
    page: Page,
    pending: Rc<()>,
) -> Result<()> {
    let resources = environment.clone();
    let callback = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
        move |result, controller| {
            let _pending = pending;
            let Some(inner) = inner.upgrade() else {
                if let Some(controller) = controller {
                    // SAFETY: on creation's STA; this controller belongs to a canceled open.
                    let _ = unsafe { controller.Close() };
                }
                return Ok(());
            };
            if result
                .and_then(|()| present(controller))
                .and_then(|controller| {
                    *inner.controller.borrow_mut() = Some(controller.clone());
                    configure(&resources, &controller, &inner, parent, page)
                })
                .is_err()
            {
                inner.fail();
            }
            Ok(())
        },
    ));
    // SAFETY: only requested while the eframe-owned HWND is live; completion handles cancellation.
    unsafe { environment.CreateCoreWebView2Controller(parent, &callback) }
}

fn configure(
    environment: &ICoreWebView2Environment,
    controller: &ICoreWebView2Controller,
    inner: &Rc<Inner>,
    parent: HWND,
    page: Page,
) -> Result<()> {
    // SAFETY: these interfaces belong to the live UI apartment. All event tokens are
    // owned by the view and released at Close; handlers hold no strong view references.
    unsafe {
        controller.SetIsVisible(false)?;
        controller.SetBounds(rect(inner.bounds.get()))?;
        let web = controller.CoreWebView2()?;
        let settings = web.Settings()?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsWebMessageEnabled(true)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings3>()?
            .SetAreBrowserAcceleratorKeysEnabled(false)?;
        let form = settings.cast::<ICoreWebView2Settings4>()?;
        form.SetIsPasswordAutosaveEnabled(false)?;
        form.SetIsGeneralAutofillEnabled(false)?;
        controller
            .cast::<ICoreWebView2Controller4>()?
            .SetAllowExternalDrop(false)?;
        let mut token = 0;
        controller.add_MoveFocusRequested(
            &MoveFocusRequestedEventHandler::create(Box::new(move |_, args| {
                present(args)?.SetHandled(true)?;
                SetFocus(Some(parent)).map(|_| ())
            })),
            &mut token,
        )?;
        let origin = url::Url::parse(&page.url)
            .expect("local player URL")
            .origin();
        web.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let args = present(args)?;
                let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
                args.PermissionKind(&mut kind)?;
                let uri = returned_text(2048, |out| args.Uri(out))?;
                let allowed = kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY
                    && uri
                        .and_then(|uri| url::Url::parse(&uri).ok())
                        .is_some_and(|uri| {
                            uri.origin() == origin
                                || uri.origin().ascii_serialization() == "https://www.youtube.com"
                        });
                args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()?
                    .SetSavesInProfile(false)?;
                args.SetState(if allowed {
                    COREWEBVIEW2_PERMISSION_STATE_ALLOW
                } else {
                    COREWEBVIEW2_PERMISSION_STATE_DENY
                })
            })),
            &mut token,
        )?;
        web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, args| {
                let args = present(args)?;
                args.SetCancel(true)?;
                args.SetHandled(true)
            })),
            &mut token,
        )?;

        let page_url = page.url.clone();
        let context = inner.context.clone();
        web.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let args = present(args)?;
                let uri = returned_text(2048, |out| args.Uri(out))?;
                if uri.as_deref() != Some(&page_url) {
                    args.SetCancel(true)?;
                    external_video(&context, uri.as_deref(), |out| args.IsUserInitiated(out))?;
                }
                Ok(())
            })),
            &mut token,
        )?;

        let context = inner.context.clone();
        web.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let args = present(args)?;
                args.SetHandled(true)?;
                let uri = returned_text(2048, |out| args.Uri(out))?;
                external_video(&context, uri.as_deref(), |out| args.IsUserInitiated(out))
            })),
            &mut token,
        )?;

        let weak = Rc::downgrade(inner);
        web.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                let mut success = BOOL(0);
                let args = present(args)?;
                args.IsSuccess(&mut success)?;
                let mut error = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
                args.WebErrorStatus(&mut error)?;
                if !success.as_bool()
                    && error != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED
                    && let Some(inner) = weak.upgrade()
                    && inner.state.borrow_mut().view(Instant::now()).status == Status::Loading
                {
                    inner.fail();
                }
                Ok(())
            })),
            &mut token,
        )?;
        let weak = Rc::downgrade(inner);
        web.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                if let Some(inner) = weak.upgrade() {
                    inner.fail();
                }
                Ok(())
            })),
            &mut token,
        )?;

        let expected = page.url.clone();
        let weak = Rc::downgrade(inner);
        web.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let received = Instant::now();
                if let Some(inner) = weak.upgrade() {
                    let args = present(args)?;
                    if returned_text(2048, |out| args.Source(out))?.as_deref() == Some(&expected)
                        && let Some(json) = returned_text(2048, |out| args.WebMessageAsJson(out))?
                        && inner
                            .state
                            .borrow_mut()
                            .message(&expected, &expected, &json, received)
                    {
                        inner.context.request_repaint();
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        web.AddWebResourceRequestedFilter(
            &HSTRING::from(&page.filter),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        )?;
        let resources = environment.clone();
        let address = HSTRING::from(&page.url);
        web.add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let args = present(args)?;
            let request = args.Request()?;
            let allowed = returned_text(2048, |out| request.Uri(out))?.as_deref() == Some(&page.url)
                && returned_text(16, |out| request.Method(out))?.as_deref() == Some("GET");
            let response = if allowed {
                let stream = SHCreateMemStream(Some(page.html.as_bytes())).ok_or_else(|| Error::from_hresult(E_OUTOFMEMORY))?;
                let headers = HSTRING::from(format!("Content-Type: text/html; charset=utf-8\r\nContent-Security-Policy: {}\r\nReferrer-Policy: strict-origin-when-cross-origin\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff", page.csp));
                resources.CreateWebResourceResponse(&stream, 200, &HSTRING::from("OK"), &headers)?
            } else {
                resources.CreateWebResourceResponse(None::<&IStream>, 404, &HSTRING::from("Not Found"), PCWSTR::null())?
            };
            args.SetResponse(&response)
        })), &mut token)?;
        prepare_playback_permission(&web, &address, inner)?;
        controller.SetIsVisible(inner.visible.get())?;
    }
    inner.context.request_repaint();
    Ok(())
}

fn prepare_playback_permission(
    web: &ICoreWebView2,
    address: &HSTRING,
    inner: &Rc<Inner>,
) -> Result<()> {
    let origin = url::Url::parse(&address.to_string_lossy())
        .expect("local player URL")
        .origin()
        .ascii_serialization();
    // SAFETY: the controlled local page and its official iframe are the only
    // documents granted autoplay in the dedicated profile. The page itself
    // only asks the player to start after a native or embedded user action.
    unsafe {
        let Ok(profile) = web
            .cast::<ICoreWebView2_13>()
            .and_then(|web| web.Profile())
            .and_then(|profile| profile.cast::<ICoreWebView2Profile4>())
        else {
            return web.Navigate(address);
        };
        let weak = Rc::downgrade(inner);
        let target = web.clone();
        let destination = address.clone();
        let iframe_profile = profile.clone();
        let ready = SetPermissionStateCompletedHandler::create(Box::new(move |_| {
            if let Some(inner) = weak.upgrade() {
                let fallback = target.clone();
                let fallback_address = destination.clone();
                let completed = SetPermissionStateCompletedHandler::create(Box::new(move |_| {
                    if let Some(inner) = weak.upgrade()
                        && target.Navigate(&destination).is_err()
                    {
                        inner.fail();
                    }
                    Ok(())
                }));
                if iframe_profile
                    .SetPermissionState(
                        COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY,
                        &HSTRING::from("https://www.youtube.com"),
                        COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                        &completed,
                    )
                    .is_err()
                    && fallback.Navigate(&fallback_address).is_err()
                {
                    inner.fail();
                }
            }
            Ok(())
        }));
        if profile
            .SetPermissionState(
                COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY,
                &HSTRING::from(origin),
                COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                &ready,
            )
            .is_err()
        {
            web.Navigate(address)
        } else {
            Ok(())
        }
    }
}

fn returned_text(
    max_units: usize,
    read: impl FnOnce(*mut PWSTR) -> Result<()>,
) -> Result<Option<String>> {
    let mut pointer = PWSTR::null();
    let result = read(&mut pointer);
    // SAFETY: WebView2 getters supply a NUL-terminated COM allocation, also freed
    // for rejected values. Stop at the first NUL or the caller's allocation limit.
    let bounded =
        !pointer.is_null() && (0..=max_units).any(|i| unsafe { *pointer.as_ptr().add(i) == 0 });
    if bounded {
        let text = take_pwstr(pointer);
        result.map(|()| Some(text))
    } else {
        drop(webview2_com::CoTaskMemPWSTR::from(pointer));
        result.map(|()| None)
    }
}

fn external_video(
    context: &Context,
    uri: Option<&str>,
    initiated: impl FnOnce(*mut BOOL) -> Result<()>,
) -> Result<()> {
    let mut user = BOOL(0);
    initiated(&mut user)?;
    if user.as_bool()
        && let Some(url) = uri
        && let Ok(id) = normalize_youtube_id(url)
    {
        context.open_url(OpenUrl::new_tab(watch_url(&id)));
    }
    Ok(())
}

fn rect(bounds: Bounds) -> RECT {
    RECT {
        left: bounds.left,
        top: bounds.top,
        right: bounds.right,
        bottom: bounds.bottom,
    }
}

impl Host {
    pub(super) fn tracing(&self) -> bool {
        self.inner.state.borrow().trace.is_some()
    }

    pub(super) fn trace_event(&self, make_row: impl FnOnce() -> serde_json::Value) -> bool {
        self.inner
            .state
            .borrow()
            .trace
            .as_ref()
            .is_some_and(|trace| trace.write(make_row()))
    }

    pub(super) fn trace_frame(
        &self,
        projection: &ProjectionTrace,
        measure: Option<usize>,
        rendered: Option<(f64, eframe::egui::Pos2)>,
        scroll: eframe::egui::Vec2,
    ) {
        if let Some(trace) = &mut self.inner.state.borrow_mut().trace {
            trace.frame(Instant::now(), projection, measure, rendered, scroll);
        }
    }

    pub(super) fn view(&self, now: Instant) -> View {
        let (view, probe) = {
            let mut state = self.inner.state.borrow_mut();
            let view = state.view(now);
            let probe = if matches!(view.status, Status::Playback(_)) {
                state
                    .trace
                    .as_mut()
                    .and_then(|trace| trace.probe(Instant::now()))
            } else {
                None
            };
            (view, probe)
        };
        if let Some(probe) = probe {
            let _ = self.post_json(&probe);
        }
        view
    }

    /// The process that plays the video's sound, itself or through one it started.
    pub(super) fn process(&self) -> Option<u32> {
        let controller = self.inner.controller.borrow();
        let mut process = 0;
        // SAFETY: the controller is live on its STA, and the output slot is valid.
        unsafe {
            let web = controller.as_ref()?.CoreWebView2().ok()?;
            web.BrowserProcessId(&mut process).ok()?;
        }
        (process != 0).then_some(process)
    }

    pub(super) fn listen(&self, ear: Option<std::sync::mpsc::Sender<Message>>) {
        self.inner.state.borrow_mut().ear = ear;
    }

    pub(super) fn send(&self, command: Command, now: Instant) {
        self.try_send(command, now);
    }

    pub(super) fn try_send(&self, command: Command, now: Instant) -> bool {
        let request = self.inner.state.borrow_mut().ready_command(command, now);
        request.is_some_and(|request| self.post(request))
    }

    pub(super) fn seek_preview(&self, position: u64, now: Instant) -> bool {
        let request = self
            .inner
            .state
            .borrow_mut()
            .ready_preview_seek(position, now);
        request.is_some_and(|request| self.post(request))
    }

    pub(super) fn seek_practice(&self, position: u64, now: Instant) -> bool {
        let request = self
            .inner
            .state
            .borrow_mut()
            .ready_practice_seek(position, now);
        request.is_some_and(|request| self.post(request))
    }

    pub(super) fn interrupt(&self, command: Command, now: Instant) {
        let request = self.inner.state.borrow_mut().interrupt(command, now);
        if let Some(request) = request {
            self.post(request);
        }
    }

    pub(super) fn pause_for_hide(&self, now: Instant) {
        let request = self.inner.state.borrow_mut().pause_for_hide(now);
        if let Some(request) = request {
            self.post(request);
        }
    }

    fn post(&self, request: Request) -> bool {
        let result = self.post_json(&request);
        if result.is_err() {
            self.inner.state.borrow_mut().delivery_failed();
        } else {
            self.inner.state.borrow_mut().delivered(&request);
        }
        self.inner.context.request_repaint();
        result.is_ok()
    }

    fn post_json(&self, message: &impl serde::Serialize) -> Result<()> {
        let json = serde_json::to_string(message).map_err(|_| Error::from_hresult(E_FAIL))?;
        let controller = self.inner.controller.borrow();
        let controller = present(controller.as_ref())?;
        // SAFETY: the controller belongs to the UI apartment. Only the app's
        // own top-level document receives this serialized message.
        unsafe {
            controller
                .CoreWebView2()?
                .PostWebMessageAsJson(&HSTRING::from(json))
        }
    }

    pub(super) fn focus(&self) {
        if let Some(controller) = self.inner.controller.borrow().as_ref() {
            // SAFETY: the controller and parent are still live on this UI thread.
            let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }

    /// Gives the keyboard back to the app, if the player has it.
    pub(super) fn release_focus(&self) {
        // SAFETY: the parent is live on this UI thread. Focus outside the player is left alone.
        unsafe {
            let focus = GetFocus();
            if !focus.is_invalid() && IsChild(self.inner.parent, focus).as_bool() {
                let _ = SetFocus(Some(self.inner.parent));
            }
        }
    }

    pub(super) fn set_visible(&self, visible: bool) {
        if self.inner.visible.replace(visible) != visible
            && let Some(controller) = self.inner.controller.borrow().as_ref()
        {
            // SAFETY: the controller is live on its STA. Native muting while
            // invisible also covers the brief pause handshake if the window
            // becomes too small to keep the WebView visible.
            let changed = unsafe {
                controller
                    .CoreWebView2()
                    .and_then(|web| web.cast::<ICoreWebView2_8>())
                    .and_then(|web| web.SetIsMuted(!visible))
                    .and_then(|()| controller.SetIsVisible(visible))
            };
            if changed.is_err() {
                self.inner.fail();
            }
        }
    }

    pub(super) fn set_bounds(&self, bounds: Bounds) {
        if self.inner.bounds.replace(bounds) != bounds
            && let Some(controller) = self.inner.controller.borrow().as_ref()
        {
            // SAFETY: live STA controller and parent; RECT is in the HWND's client pixels.
            if unsafe { controller.SetBounds(rect(bounds)) }.is_err() {
                self.inner.fail();
            }
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(controller) = self.inner.controller.borrow_mut().take() {
            // SAFETY: the child and parent are still on this UI thread. Return
            // keyboard focus before closing a focused child, without taking it
            // away from an already active native dialog or another application.
            self.release_focus();
            unsafe {
                let _ = controller.Close();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parked_session_releases_the_weak_target_of_late_webview_callbacks() {
        let inner = Rc::new(Inner {
            parent: HWND::default(),
            controller: RefCell::new(None),
            state: RefCell::new(State::new(Uuid::new_v4(), "M7lc1UVf-VE".to_owned())),
            context: Context::default(),
            bounds: Cell::new(Bounds {
                left: 0,
                top: 0,
                right: 480,
                bottom: 270,
            }),
            visible: Cell::new(true),
        });
        let callback_target = Rc::downgrade(&inner);
        let host = Host { inner };
        // Release the actual host type on park. No native controller or network
        // is needed to test the weak ownership used by WebView2 events.
        drop(host);
        assert!(callback_target.upgrade().is_none());
    }
}
