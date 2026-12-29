//! Row D: Low-level Win32 OLE `IDropTarget` COM object & registration.
//! Reused by both `MainWindow` (blueprint 2.3) and `MiniTarget` (blueprint 2.4).

/// Converts client physical pixels to logical window pixels using the current
/// window DPI (`96` = 100%, `144` = 150%, `192` = 200%).
pub fn client_to_logical(client_x: i32, client_y: i32, dpi: u32) -> (f32, f32) {
    let effective_dpi = if dpi == 0 { 96 } else { dpi };
    let scale = (effective_dpi as f32 / 96.0).max(0.5);
    (client_x as f32 / scale, client_y as f32 / scale)
}

#[cfg(windows)]
mod imp {
    use std::cell::Cell;
    use std::rc::Rc;

    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::winit_030::WinitWindowAccessor;
    use windows::Win32::Foundation::{HWND, POINT, POINTL};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::{
        DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
        OleInitialize, OleUninitialize, RegisterDragDrop, RevokeDragDrop,
    };
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::IsWindow;
    use windows::core::{Ref, Result, implement};

    use super::client_to_logical;
    use crate::drop::{DropEvent, data};

    #[implement(IDropTarget)]
    struct WinDropTarget {
        hwnd: HWND,
        accepted: Cell<bool>,
        last_pt: Cell<Option<(i32, i32)>>,
        can_accept: Box<dyn Fn() -> bool>,
        on_event: Rc<dyn Fn(DropEvent)>,
    }

    impl WinDropTarget {
        fn to_logical(&self, pt: &POINTL) -> (f32, f32) {
            let mut client = POINT { x: pt.x, y: pt.y };
            // SAFETY: `self.hwnd` is the registered window handle; queries
            // current DPI per event (PoC fix #1) and converts coordinates.
            let dpi = unsafe {
                let _ = ScreenToClient(self.hwnd, &mut client);
                GetDpiForWindow(self.hwnd)
            };
            client_to_logical(client.x, client.y, dpi)
        }

        fn read_effect(pdweffect: *mut DROPEFFECT) -> DROPEFFECT {
            if pdweffect.is_null() {
                DROPEFFECT_NONE
            } else {
                // SAFETY: OLE passes a valid initialized pointer when non-null.
                unsafe { *pdweffect }
            }
        }

        fn write_effect(pdweffect: *mut DROPEFFECT, effect: DROPEFFECT) {
            if !pdweffect.is_null() {
                // SAFETY: OLE guarantees `pdweffect` is writable when non-null.
                unsafe { *pdweffect = effect };
            }
        }
    }

    impl IDropTarget_Impl for WinDropTarget_Impl {
        fn DragEnter(
            &self,
            pdataobj: Ref<'_, IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> Result<()> {
            let allowed = WinDropTarget::read_effect(pdweffect);
            let ok = (self.can_accept)() && data::win::accepts(pdataobj, allowed);
            self.accepted.set(ok);
            self.last_pt.set(None);
            if !ok {
                WinDropTarget::write_effect(pdweffect, DROPEFFECT_NONE);
                return Ok(());
            }
            self.last_pt.set(Some((pt.x, pt.y)));
            let (x, y) = self.to_logical(pt);
            (self.on_event)(DropEvent::Over { x, y });
            WinDropTarget::write_effect(pdweffect, DROPEFFECT_COPY);
            Ok(())
        }

        fn DragOver(
            &self,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> Result<()> {
            let allowed = WinDropTarget::read_effect(pdweffect);
            if !self.accepted.get() || (allowed & DROPEFFECT_COPY).0 == 0 || !(self.can_accept)() {
                WinDropTarget::write_effect(pdweffect, DROPEFFECT_NONE);
                return Ok(());
            }
            let cur = (pt.x, pt.y);
            if self.last_pt.get() != Some(cur) {
                self.last_pt.set(Some(cur));
                let (x, y) = self.to_logical(pt);
                (self.on_event)(DropEvent::Over { x, y });
            }
            WinDropTarget::write_effect(pdweffect, DROPEFFECT_COPY);
            Ok(())
        }

        fn DragLeave(&self) -> Result<()> {
            let was_accepted = self.accepted.replace(false);
            self.last_pt.set(None);
            if was_accepted {
                (self.on_event)(DropEvent::Leave);
            }
            Ok(())
        }

        fn Drop(
            &self,
            pdataobj: Ref<'_, IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> Result<()> {
            let was_accepted = self.accepted.replace(false);
            self.last_pt.set(None);
            if !was_accepted || !(self.can_accept)() {
                WinDropTarget::write_effect(pdweffect, DROPEFFECT_NONE);
                return Ok(());
            }
            let Some(payload) = data::win::extract(pdataobj) else {
                (self.on_event)(DropEvent::Leave);
                WinDropTarget::write_effect(pdweffect, DROPEFFECT_NONE);
                return Ok(());
            };
            let (x, y) = self.to_logical(pt);
            (self.on_event)(DropEvent::Drop { x, y, payload });
            WinDropTarget::write_effect(pdweffect, DROPEFFECT_COPY);
            Ok(())
        }
    }

    pub struct Registration {
        hwnd: HWND,
        ole_owned: bool,
    }

    impl Registration {
        pub fn revoke(&mut self) {
            if self.hwnd.0.is_null() {
                return;
            }
            let hwnd = self.hwnd;
            self.hwnd = HWND(std::ptr::null_mut());
            // SAFETY: `hwnd` was registered via `RegisterDragDrop`; `IsWindow`
            // prevents revoking an already-destroyed handle (PoC fix #4).
            unsafe {
                if IsWindow(Some(hwnd)).as_bool() {
                    let _ = RevokeDragDrop(hwnd);
                }
                if self.ole_owned {
                    OleUninitialize();
                    self.ole_owned = false;
                }
            }
        }
    }

    impl Drop for Registration {
        fn drop(&mut self) {
            self.revoke();
        }
    }

    /// Registers our `IDropTarget` on `hwnd`, revoking winit's default first.
    pub fn register_hwnd(
        hwnd_raw: isize,
        can_accept: impl Fn() -> bool + 'static,
        on_event: impl Fn(DropEvent) + 'static,
    ) -> std::result::Result<Registration, String> {
        let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
        // SAFETY: Called on the Win32 UI thread for a live `HWND` obtained from
        // `raw_window_handle`. `RegisterDragDrop` holds its own COM refcount.
        unsafe {
            let ole_owned = OleInitialize(None).is_ok();
            let _ = RevokeDragDrop(hwnd);
            let target: IDropTarget = WinDropTarget {
                hwnd,
                accepted: Cell::new(false),
                last_pt: Cell::new(None),
                can_accept: Box::new(can_accept),
                on_event: Rc::new(on_event),
            }
            .into();
            if let Err(err) = RegisterDragDrop(hwnd, &target) {
                if ole_owned {
                    OleUninitialize();
                }
                return Err(format!("RegisterDragDrop failed: {err}"));
            }
            Ok(Registration { hwnd, ole_owned })
        }
    }

    /// Extracts the Win32 `HWND` from any Slint window once winit creates it.
    pub fn window_hwnd(window: &slint::Window) -> Option<isize> {
        window
            .with_winit_window(|winit_win| {
                let handle = winit_win.window_handle().ok()?;
                match handle.as_raw() {
                    RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
                    _ => None,
                }
            })
            .flatten()
    }
}

#[cfg(windows)]
pub use imp::{Registration, register_hwnd, window_hwnd};
