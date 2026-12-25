use lineto_doc::{ElementId, WebpageSource};
use lineto_ui::{WebPreview, WebPreviewEvent, WebPreviewHost};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, CoTaskMemPWSTR, ContentLoadingEventHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DOMContentLoadedEventHandler,
    FrameContentLoadingEventHandler, FrameCreatedEventHandler, FrameDOMContentLoadedEventHandler,
    FrameNavigationCompletedEventHandler, FrameNavigationStartingEventHandler,
    LaunchingExternalUriSchemeEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_WEB_ERROR_STATUS, COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED,
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET, COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED,
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED,
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT, CreateCoreWebView2Environment, ICoreWebView2_2,
        ICoreWebView2_4, ICoreWebView2_18, ICoreWebView2ContentLoadingEventArgs,
        ICoreWebView2DOMContentLoadedEventArgs, ICoreWebView2Environment, ICoreWebView2Frame2,
        ICoreWebView2NavigationCompletedEventArgs, ICoreWebView2NavigationCompletedEventArgs2,
        ICoreWebView2Settings4,
    },
    NavigationCompletedEventHandler,
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::{
            Input::KeyboardAndMouse::{GetActiveWindow, GetFocus, SetFocus, VK_ESCAPE},
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GetParent, IsChild, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_NCDESTROY, WM_RBUTTONDOWN,
            },
        },
    },
    core::{BOOL, Interface, PWSTR},
};
use wry::{
    PermissionResponse, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Loading,
    Loaded,
    Exit,
    Failed(&'static str),
    HttpError(i32),
}

struct Active {
    source: WebpageSource,
    view: WebView,
    state: Rc<Cell<State>>,
    created: Instant,
    geometry: Option<([i32; 4], [i32; 4])>,
    visible: bool,
}

pub(crate) struct NativeWebPreview {
    ctx: egui::Context,
    active: HashMap<ElementId, Active>,
    environment: Option<EnvironmentRequest>,
    apartment: Result<BrowserApartment, String>,
}

struct BrowserApartment;

impl BrowserApartment {
    fn enter() -> Result<Self, String> {
        // SAFETY: NativeWebPreview is confined to the UI thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }
            .map(|()| Self)
            .map_err(|error| format!("无法启动网页组件：{error}"))
    }
}

impl Drop for BrowserApartment {
    fn drop(&mut self) {
        // SAFETY: balances the successful initialization on the owning thread.
        unsafe { CoUninitialize() };
    }
}

struct EnvironmentRequest {
    started: Instant,
    result: Rc<RefCell<Option<Result<ICoreWebView2Environment, String>>>>,
}

impl EnvironmentRequest {
    fn start(ctx: egui::Context) -> Result<Self, String> {
        let result = Rc::new(RefCell::new(None));
        let completed = result.clone();
        // SAFETY: called on the native UI thread; WebView2 invokes this callback
        // on the same thread. Returning now lets the app paint before startup completes.
        unsafe {
            CreateCoreWebView2Environment(&CreateCoreWebView2EnvironmentCompletedHandler::create(
                Box::new(move |status, environment| {
                    let value = status
                        .map_err(|error| format!("无法启动 WebView2：{error}"))
                        .and_then(|()| {
                            environment.ok_or_else(|| "WebView2 未返回浏览器环境".into())
                        });
                    completed.replace(Some(value));
                    ctx.request_repaint();
                    Ok(())
                }),
            ))
        }
        .map_err(|error| format!("无法启动 WebView2：{error}"))?;
        Ok(Self {
            started: Instant::now(),
            result,
        })
    }
}

impl NativeWebPreview {
    pub(crate) fn new(ctx: egui::Context) -> Self {
        Self {
            ctx,
            active: HashMap::new(),
            environment: None,
            apartment: BrowserApartment::enter(),
        }
    }

    fn environment(&mut self) -> Result<Option<ICoreWebView2Environment>, String> {
        self.apartment.as_ref().map_err(Clone::clone)?;
        let Some(request) = &self.environment else {
            self.environment = Some(EnvironmentRequest::start(self.ctx.clone())?);
            return Ok(None);
        };
        let result = request.result.borrow().clone();
        if let Some(Ok(environment)) = result {
            return Ok(Some(environment));
        }
        if let Some(Err(error)) = result {
            self.environment = None;
            return Err(error);
        }
        if request.started.elapsed() >= Duration::from_secs(15) {
            self.environment = None;
            return Err("浏览器启动超时".into());
        }
        Ok(None)
    }

    fn update_card(
        &mut self,
        frame: &eframe::Frame,
        preview: &WebPreview<'_>,
    ) -> Option<WebPreviewEvent> {
        let bounds = pixels(preview.bounds, preview.pixels_per_point);
        let clip = pixels(preview.clip, preview.pixels_per_point);
        let visible = bounds[2] > bounds[0]
            && bounds[3] > bounds[1]
            && clip[2] > clip[0]
            && clip[3] > clip[1];

        if self
            .active
            .get(&preview.id)
            .is_some_and(|view| &view.source != preview.source)
            && let Some(mut old) = self.active.remove(&preview.id)
        {
            old.hide();
        }
        if !self.active.contains_key(&preview.id) {
            if !visible {
                return None;
            }
            let environment = match self.environment() {
                Ok(Some(environment)) => environment,
                Ok(None) => return Some(WebPreviewEvent::Loading),
                Err(error) => return Some(WebPreviewEvent::Failed(error)),
            };
            match Active::new(frame, preview.source, &self.ctx, environment, bounds) {
                Ok(active) => {
                    self.active.insert(preview.id, active);
                }
                Err(error) => return Some(WebPreviewEvent::Failed(error)),
            }
        }
        let active = self.active.get_mut(&preview.id)?;
        let mut state = active.state.get();
        if state == State::Loading && active.created.elapsed() >= Duration::from_secs(15) {
            state = State::Failed("网页加载超时");
        }
        let show = visible && state == State::Loaded;
        if matches!(state, State::Loading | State::Loaded)
            && (active.geometry != Some((bounds, clip)) || active.visible != show)
        {
            if active.apply_geometry(bounds, clip, show).is_err() {
                state = State::Failed("无法显示网页视图");
            } else {
                active.geometry = Some((bounds, clip));
                active.visible = show;
            }
        }
        let event = match state {
            State::Loading => WebPreviewEvent::Loading,
            State::Loaded => WebPreviewEvent::Loaded,
            State::Exit => WebPreviewEvent::Exit,
            State::Failed(message) => WebPreviewEvent::Failed(message.into()),
            State::HttpError(status) => WebPreviewEvent::Failed(format!("HTTP {status}")),
        };
        if matches!(state, State::Exit | State::Failed(_) | State::HttpError(_)) {
            if state == State::Exit {
                let _ = active.view.focus_parent();
            }
            active.hide();
            self.active.remove(&preview.id);
        }
        Some(event)
    }
}

impl WebPreviewHost for NativeWebPreview {
    fn update(
        &mut self,
        frame: &eframe::Frame,
        previews: &[WebPreview<'_>],
    ) -> Vec<(ElementId, WebPreviewEvent)> {
        self.active.retain(|id, view| {
            let requested = previews.iter().any(|preview| preview.id == *id);
            if !requested {
                view.hide();
            }
            requested
        });
        previews
            .iter()
            .filter_map(|preview| {
                self.update_card(frame, preview)
                    .map(|event| (preview.id, event))
            })
            .collect()
    }

    fn hide(&mut self) {
        for active in self.active.values_mut() {
            active.hide();
        }
    }
}

impl Active {
    fn new(
        frame: &eframe::Frame,
        source: &WebpageSource,
        ctx: &egui::Context,
        environment: ICoreWebView2Environment,
        bounds: [i32; 4],
    ) -> Result<Self, String> {
        let source = source.normalized().ok_or("网页内容无效")?;
        let embedded = matches!(&source, WebpageSource::Url { direct: false, .. });
        let direct = matches!(&source, WebpageSource::Url { direct: true, .. });
        let static_html = matches!(&source, WebpageSource::Html(_));
        let wrapper_pending = Cell::new(true);
        let view = WebViewBuilder::new()
            .with_visible(false)
            .with_focused(false)
            .with_incognito(true)
            .with_bounds(native_bounds(bounds))
            .with_environment(environment)
            .with_devtools(false)
            .with_hotkeys_zoom(false)
            .with_default_context_menus(false)
            .with_browser_accelerator_keys(false)
            .with_general_autofill_enabled(false)
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_navigation_handler(move |target| {
                if direct {
                    lineto_doc::webpage_url(&target).is_some()
                } else {
                    (target.starts_with("data:text/html") || target == "about:blank")
                        && wrapper_pending.replace(false)
                }
            })
            .build_as_child(frame)
            .map_err(|error| format!("无法启动 WebView2：{error}"))?;
        let state = Rc::new(Cell::new(State::Loading));
        attach_parent_pointer(&view).map_err(|error| format!("无法接入画布输入：{error}"))?;
        attach_native_events(&view, &state, ctx, embedded, static_html)
            .map_err(|error| format!("无法接入网页视图：{error}"))?;
        match &source {
            WebpageSource::Url { url, direct: true } => view.load_url(url),
            WebpageSource::Url { url, direct: false } => view.load_html(&iframe_document(url)),
            WebpageSource::Html(html) => view.load_html(&static_document(html)),
        }
        .map_err(|error| format!("无法加载网页：{error}"))?;
        Ok(Self {
            source,
            view,
            state,
            created: Instant::now(),
            geometry: None,
            visible: false,
        })
    }

    fn hide(&mut self) {
        if self.visible {
            let _ = self.view.set_visible(false);
            self.visible = false;
        }
    }

    fn apply_geometry(&self, bounds: [i32; 4], clip: [i32; 4], visible: bool) -> Result<(), ()> {
        if !visible {
            return self.view.set_visible(false).map_err(|_| ());
        }
        let [left, top, ..] = bounds;
        self.view
            .set_bounds(native_bounds(bounds))
            .map_err(|_| ())?;
        // SAFETY: WebView owns this HWND on the GUI thread. SetWindowRgn takes the
        // region handle only on success, so the failure path releases it here.
        let applied = unsafe {
            let region =
                CreateRectRgn(clip[0] - left, clip[1] - top, clip[2] - left, clip[3] - top);
            if region.is_invalid() {
                return Err(());
            }
            let result = SetWindowRgn(self.view.hwnd(), Some(region), true) != 0;
            if !result {
                let _ = DeleteObject(region.into());
            }
            result
        };
        if !applied {
            return Err(());
        }
        if !self.visible {
            self.view.set_visible(true).map_err(|_| ())?;
        }
        Ok(())
    }
}

fn attach_parent_pointer(view: &WebView) -> windows::core::Result<()> {
    // SAFETY: the view and its parent belong to the current UI thread. Re-registering
    // the same callback and ID updates the existing subclass; there is no borrowed data.
    unsafe { SetWindowSubclass(GetParent(view.hwnd())?, Some(parent_pointer), 0, 0).ok() }
}

unsafe extern "system" fn parent_pointer(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: Windows calls this on the owning window thread. Restore focus before
    // winit handles the press, or egui cancels the canvas gesture as unfocused.
    unsafe {
        if matches!(message, WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN)
            && GetActiveWindow() == hwnd
            && IsChild(hwnd, GetFocus()).as_bool()
        {
            let _ = SetFocus(Some(hwnd));
        } else if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(parent_pointer), id);
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

fn iframe_document(url: &str) -> String {
    let url = url
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<!doctype html><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; frame-src http: https:; style-src 'unsafe-inline'">
<style>html,body,iframe{{margin:0;width:100%;height:100%;overflow:hidden;border:0;display:block}}</style>
<iframe sandbox="allow-scripts allow-forms allow-same-origin" referrerpolicy="no-referrer" src="{url}" title="网页预览"></iframe>"#,
    )
}

fn static_document(html: &str) -> String {
    // 固定在用户内容之前，静态 HTML 可带样式与内嵌资源，加载时无需联网。
    format!(
        r#"<!doctype html><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; base-uri 'none'; form-action 'none'">
{html}"#,
    )
}

fn pixels(rect: egui::Rect, scale: f32) -> [i32; 4] {
    [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(|value| (value * scale).round() as i32)
}

fn native_bounds([left, top, right, bottom]: [i32; 4]) -> wry::Rect {
    wry::Rect {
        position: wry::dpi::PhysicalPosition::new(left, top).into(),
        size: wry::dpi::PhysicalSize::new(right - left, bottom - top).into(),
    }
}

fn completed_navigation(
    args: &ICoreWebView2NavigationCompletedEventArgs,
) -> windows::core::Result<Option<State>> {
    // SAFETY: args is borrowed from the active WebView2 completion callback.
    unsafe {
        let mut status = 0;
        if let Ok(http) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
            http.HttpStatusCode(&mut status)?;
        }
        if status >= 400 {
            return Ok(Some(State::HttpError(status)));
        }
        let mut success = BOOL::default();
        args.IsSuccess(&mut success)?;
        Ok(success.as_bool().then_some(State::Loaded))
    }
}

fn content_navigation(
    args: Option<ICoreWebView2ContentLoadingEventArgs>,
) -> windows::core::Result<Option<u64>> {
    let Some(args) = args else { return Ok(None) };
    let mut error_page = BOOL::default();
    let mut id = 0;
    // SAFETY: the callback owns these arguments and the out values live through each call.
    unsafe {
        args.IsErrorPage(&mut error_page)?;
        args.NavigationId(&mut id)?;
    }
    Ok((!error_page.as_bool()).then_some(id))
}

fn show_ready_page(
    args: Option<ICoreWebView2DOMContentLoadedEventArgs>,
    content: Option<u64>,
    page: &Cell<State>,
    ctx: &egui::Context,
) -> windows::core::Result<()> {
    if let Some(args) = args
        && page.get() == State::Loading
    {
        let mut id = 0;
        // SAFETY: args belongs to the current navigation callback.
        unsafe { args.NavigationId(&mut id)? };
        if content == Some(id) {
            page.set(State::Loaded);
            ctx.request_repaint();
        }
    }
    Ok(())
}

fn attach_native_events(
    view: &WebView,
    state: &Rc<Cell<State>>,
    ctx: &egui::Context,
    embedded: bool,
    static_html: bool,
) -> windows::core::Result<()> {
    let exit = state.clone();
    let page = state.clone();
    let exit_ctx = ctx.clone();
    let page_ctx = ctx.clone();
    // SAFETY: all WebView2 interfaces and event handlers are created and used on the
    // same desktop GUI thread. Event arguments and out values are scoped to the callbacks.
    unsafe {
        let mut token = 0;
        let settings = view.webview().Settings()?;
        settings.SetIsWebMessageEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        if static_html {
            settings.SetIsScriptEnabled(false)?;
        }
        settings
            .cast::<ICoreWebView2Settings4>()?
            .SetIsPasswordAutosaveEnabled(false)?;
        view.webview()
            .cast::<ICoreWebView2_18>()?
            .add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetCancel(true)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        view.controller().add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut key = 0;
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                    args.VirtualKey(&mut key)?;
                    args.KeyEventKind(&mut kind)?;
                    if key == u32::from(VK_ESCAPE.0) && kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    {
                        args.SetHandled(true)?;
                        exit.set(State::Exit);
                        exit_ctx.request_repaint();
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        if !embedded {
            let view = view.webview();
            let content = Rc::new(Cell::new(None));
            let started = content.clone();
            view.add_ContentLoading(
                &ContentLoadingEventHandler::create(Box::new(move |_, args| {
                    started.set(content_navigation(args)?);
                    Ok(())
                })),
                &mut token,
            )?;
            let ready = page.clone();
            let ready_ctx = page_ctx.clone();
            view.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
                &DOMContentLoadedEventHandler::create(Box::new(move |_, args| {
                    show_ready_page(args, content.get(), &ready, &ready_ctx)
                })),
                &mut token,
            )?;
            view.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args
                        && page.get() != State::Exit
                    {
                        page.set(
                            completed_navigation(&args)?.unwrap_or(State::Failed(
                                "页面加载失败，请检查地址或在浏览器中打开",
                            )),
                        );
                        page_ctx.request_repaint();
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            return Ok(());
        }
        attach_embedded_navigation(view, page, page_ctx)
    }
}

fn attach_embedded_navigation(
    view: &WebView,
    page: Rc<Cell<State>>,
    page_ctx: egui::Context,
) -> windows::core::Result<()> {
    // SAFETY: the browser and callback arguments belong to the current UI thread.
    unsafe {
        let mut token = 0;
        let wrapper = page.clone();
        let wrapper_ctx = page_ctx.clone();
        view.webview().add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args
                    && wrapper.get() == State::Loading
                    && completed_navigation(&args)? != Some(State::Loaded)
                {
                    wrapper.set(State::Failed("无法打开内嵌预览，请尝试独立浏览器视图"));
                    wrapper_ctx.request_repaint();
                }
                Ok(())
            })),
            &mut token,
        )?;
        let webview = view.webview().cast::<ICoreWebView2_4>()?;
        let attached = Cell::new(false);
        webview.add_FrameCreated(
            &FrameCreatedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                // The trusted wrapper creates one direct iframe. Its descendants
                // also get navigation validation, but only the direct iframe drives
                // the card's loading state.
                let direct = !attached.replace(true);
                let frame = args.Frame()?.cast::<ICoreWebView2Frame2>()?;
                let navigation = Rc::new(Cell::new(None));
                let started = direct.then(|| navigation.clone());
                let mut token = 0;
                frame.add_NavigationStarting(
                    &FrameNavigationStartingEventHandler::create(Box::new(move |_, args| {
                        if let Some(args) = args {
                            let mut raw = PWSTR::null();
                            args.Uri(&mut raw)?;
                            let uri = CoTaskMemPWSTR::from(raw).to_string();
                            if lineto_doc::webpage_url(&uri).is_some() {
                                if let Some(started) = &started {
                                    let mut id = 0;
                                    args.NavigationId(&mut id)?;
                                    started.set(Some(id));
                                }
                            } else if uri != "about:blank" {
                                args.SetCancel(true)?;
                            }
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                if !direct {
                    return Ok(());
                }
                let page = page.clone();
                let ctx = page_ctx.clone();
                let content = Rc::new(Cell::new(None));
                let started = content.clone();
                frame.add_ContentLoading(
                    &FrameContentLoadingEventHandler::create(Box::new(move |_, args| {
                        started.set(content_navigation(args)?);
                        Ok(())
                    })),
                    &mut token,
                )?;
                let ready = page.clone();
                let ready_ctx = ctx.clone();
                let expected = navigation.clone();
                frame.add_DOMContentLoaded(
                    &FrameDOMContentLoadedEventHandler::create(Box::new(move |_, args| {
                        show_ready_page(
                            args,
                            content.get().filter(|id| Some(*id) == expected.get()),
                            &ready,
                            &ready_ctx,
                        )
                    })),
                    &mut token,
                )?;
                frame.add_NavigationCompleted(
                    &FrameNavigationCompletedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let mut id = 0;
                        args.NavigationId(&mut id)?;
                        if navigation.get() != Some(id) || page.get() == State::Exit {
                            return Ok(());
                        }
                        if let Some(result) = completed_navigation(&args)? {
                            page.set(result);
                        } else {
                            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                            args.WebErrorStatus(&mut status)?;
                            let message = match status {
                                COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => "网页加载超时",
                                COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
                                | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET
                                | COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED
                                | COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => {
                                    "连接失败，请检查网络"
                                }
                                _ => "网页无法加载，站点可能禁止嵌入",
                            };
                            page.set(State::Failed(message));
                        }
                        ctx.request_repaint();
                        Ok(())
                    })),
                    &mut token,
                )?;
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}
