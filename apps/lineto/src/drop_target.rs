mod download;
mod formats;

use egui::Context;
use lineto_ui::{CanvasDrop, LineToIoApp};
use std::{cell::Cell, sync::mpsc};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, POINTL},
        Graphics::Gdi::ScreenToClient,
        System::{
            Com::IDataObject,
            Ole::{
                DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropTarget,
                IDropTarget_Impl, OleInitialize, OleUninitialize, RegisterDragDrop, RevokeDragDrop,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
    },
    core::{Ref, Result, implement},
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub(super) struct Registration(HWND);

impl Registration {
    pub(super) fn attach(
        window: &winit::window::Window,
        ctx: &Context,
        app: &mut LineToIoApp,
    ) -> Result<Self> {
        let handle = window.window_handle().map_err(|_| {
            windows::core::Error::from_hresult(windows::Win32::Foundation::E_HANDLE)
        })?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return Err(windows::Win32::Foundation::E_HANDLE.into());
        };
        let hwnd = HWND(handle.hwnd.get() as _);
        let (sender, receiver) = mpsc::sync_channel(4);
        // OLE registration belongs to the same UI thread as the window. Pair the init
        // even on registration failure; OLE may already be initialized by another owner.
        unsafe { OleInitialize(None)? };
        let target = Target {
            hwnd,
            ctx: ctx.clone(),
            sender,
            formats: formats::Formats::new(),
            accepts: Cell::new(false),
        };
        let interface: IDropTarget = target.into();
        if let Err(error) = unsafe { RegisterDragDrop(hwnd, &interface) } {
            unsafe { OleUninitialize() };
            return Err(error);
        }
        app.set_canvas_drop_receiver(receiver, download::image);
        tracing::debug!(target: "app", event = "app.canvas_drop.registered");
        Ok(Self(hwnd))
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        unsafe {
            let _ = RevokeDragDrop(self.0);
            OleUninitialize();
        }
    }
}

#[implement(IDropTarget)]
struct Target {
    hwnd: HWND,
    ctx: Context,
    sender: mpsc::SyncSender<CanvasDrop>,
    formats: formats::Formats,
    accepts: Cell<bool>,
}

fn set_effect(effect: *mut DROPEFFECT, accepts: bool) -> bool {
    // OLE supplies an in/out pointer for the duration of this callback.
    let Some(effect) = (unsafe { effect.as_mut() }) else {
        return false;
    };
    *effect = if accepts && effect.contains(DROPEFFECT_COPY) {
        DROPEFFECT_COPY
    } else if accepts && effect.contains(DROPEFFECT_LINK) {
        DROPEFFECT_LINK
    } else {
        DROPEFFECT_NONE
    };
    *effect != DROPEFFECT_NONE
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.accepts
            .set(data.as_ref().is_some_and(|data| self.formats.accepts(data)));
        set_effect(effect, self.accepts.get());
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        set_effect(effect, self.accepts.get());
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.accepts.set(false);
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        screen: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        if !set_effect(effect, self.accepts.replace(false)) {
            return Ok(());
        }
        let mut client = POINT {
            x: screen.x,
            y: screen.y,
        };
        let accepted = unsafe { ScreenToClient(self.hwnd, &mut client) }.as_bool()
            && data
                .as_ref()
                .and_then(|data| self.formats.read(data))
                .is_some_and(|(content, fallback_url)| {
                    let scale = self.ctx.pixels_per_point();
                    let position = egui::pos2(client.x as f32 / scale, client.y as f32 / scale);
                    self.sender
                        .try_send(CanvasDrop {
                            position,
                            content,
                            fallback_url,
                        })
                        .is_ok()
                });
        if accepted {
            self.ctx.request_repaint();
        } else {
            set_effect(effect, false);
        }
        Ok(())
    }
}
