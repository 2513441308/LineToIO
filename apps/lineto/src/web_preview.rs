use lineto_doc::ElementId;
use lineto_ui::{WebPreview, WebPreviewEvent, WebPreviewHost};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, CoTaskMemPWSTR, FrameCreatedEventHandler,
    FrameNavigationCompletedEventHandler, FrameNavigationStartingEventHandler,
    LaunchingExternalUriSchemeEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_WEB_ERROR_STATUS, COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED,
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET, COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED,
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED,
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT, ICoreWebView2_4, ICoreWebView2_18,
        ICoreWebView2Frame2, ICoreWebView2Settings4,
    },
};
use windows::{
    Win32::{
        Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn},
        UI::Input::KeyboardAndMouse::VK_ESCAPE,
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
}

struct Active {
    id: ElementId,
    url: String,
    view: WebView,
    state: Rc<Cell<State>>,
    created: Instant,
    geometry: Option<([i32; 4], [i32; 4])>,
    visible: bool,
}

pub(crate) struct NativeWebPreview {
    ctx: egui::Context,
    active: Option<Active>,
}

impl NativeWebPreview {
    pub(crate) fn new(ctx: egui::Context) -> Self {
        Self { ctx, active: None }
    }

    fn close(&mut self) {
        if let Some(active) = self.active.take() {
            let _ = active.view.set_visible(false);
            let _ = active.view.focus_parent();
        }
    }
}

impl WebPreviewHost for NativeWebPreview {
    fn update(
        &mut self,
        frame: &eframe::Frame,
        preview: Option<WebPreview<'_>>,
    ) -> WebPreviewEvent {
        let Some(preview) = preview else {
            self.close();
            return WebPreviewEvent::Exit;
        };
        let bounds = pixels(preview.bounds, preview.pixels_per_point);
        let clip = pixels(preview.clip, preview.pixels_per_point);
        let visible = bounds[2] > bounds[0]
            && bounds[3] > bounds[1]
            && clip[2] > clip[0]
            && clip[3] > clip[1];
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.id != preview.id || active.url != preview.url)
        {
            self.close();
        }
        if self.active.is_none() {
            if !visible {
                return WebPreviewEvent::Hidden;
            }
            match Active::new(frame, preview.id, preview.url, &self.ctx) {
                Ok(active) => self.active = Some(active),
                Err(error) => return WebPreviewEvent::Failed(error),
            }
        }
        let Some(active) = self.active.as_mut() else {
            return WebPreviewEvent::Exit;
        };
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
        match state {
            State::Loading => WebPreviewEvent::Loading,
            State::Loaded => WebPreviewEvent::Loaded,
            State::Exit => {
                self.close();
                WebPreviewEvent::Exit
            }
            State::Failed(message) => {
                self.close();
                WebPreviewEvent::Failed(message.into())
            }
        }
    }

    fn hide(&mut self) {
        if let Some(active) = self.active.as_mut() {
            let _ = active.view.set_visible(false);
            let _ = active.view.focus_parent();
            active.visible = false;
        }
    }
}

impl Active {
    fn new(
        frame: &eframe::Frame,
        id: ElementId,
        url: &str,
        ctx: &egui::Context,
    ) -> Result<Self, String> {
        let url = lineto_doc::webpage_url(url).ok_or("网页地址无效")?;
        let wrapper_pending = Cell::new(true);
        let view = WebViewBuilder::new()
            .with_visible(false)
            .with_incognito(true)
            .with_additional_browser_args("")
            .with_devtools(false)
            .with_hotkeys_zoom(false)
            .with_default_context_menus(false)
            .with_browser_accelerator_keys(false)
            .with_general_autofill_enabled(false)
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_navigation_handler(move |target| {
                // NavigateToString sends our wrapper as a single data: navigation.
                target.starts_with("data:text/html") && wrapper_pending.replace(false)
            })
            .build_as_child(frame)
            .map_err(|error| format!("无法启动 WebView2：{error}"))?;
        let state = Rc::new(Cell::new(State::Loading));
        attach_native_events(&view, &state, ctx)
            .map_err(|error| format!("无法接入网页视图：{error}"))?;
        let url_html = url
            .as_str()
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let html = format!(
            r#"<!doctype html><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; frame-src https:; style-src 'unsafe-inline'">
<style>html,body,iframe{{margin:0;width:100%;height:100%;overflow:hidden;border:0;display:block}}</style>
<iframe sandbox="allow-scripts allow-forms allow-same-origin" referrerpolicy="no-referrer" src="{url_html}" title="网页预览"></iframe>"#,
        );
        view.load_html(&html)
            .map_err(|error| format!("无法加载网页：{error}"))?;
        Ok(Self {
            id,
            url: url.into(),
            view,
            state,
            created: Instant::now(),
            geometry: None,
            visible: false,
        })
    }

    fn apply_geometry(&self, bounds: [i32; 4], clip: [i32; 4], visible: bool) -> Result<(), ()> {
        if !visible {
            return self.view.set_visible(false).map_err(|_| ());
        }
        let [left, top, right, bottom] = bounds;
        self.view
            .set_bounds(wry::Rect {
                position: wry::dpi::PhysicalPosition::new(left, top).into(),
                size: wry::dpi::PhysicalSize::new(right - left, bottom - top).into(),
            })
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
        self.view.set_visible(true).map_err(|_| ())
    }
}

fn pixels(rect: egui::Rect, scale: f32) -> [i32; 4] {
    [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(|value| (value * scale).round() as i32)
}

fn attach_native_events(
    view: &WebView,
    state: &Rc<Cell<State>>,
    ctx: &egui::Context,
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
                            if lineto_doc::webpage_url(&uri).is_some() || uri == "about:blank" {
                                if let Some(started) = &started {
                                    let mut id = 0;
                                    args.NavigationId(&mut id)?;
                                    started.set(Some(id));
                                }
                            } else {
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
                frame.add_NavigationCompleted(
                    &FrameNavigationCompletedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let mut id = 0;
                        args.NavigationId(&mut id)?;
                        if navigation.get() != Some(id) || page.get() == State::Exit {
                            return Ok(());
                        }
                        let mut success = BOOL::default();
                        args.IsSuccess(&mut success)?;
                        if success.as_bool() {
                            page.set(State::Loaded);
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
