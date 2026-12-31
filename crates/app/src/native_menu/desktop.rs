use super::{Dispatch, GROUPS};
use muda::{Menu, MenuEvent, MenuItem, Submenu};
use std::sync::Arc;

// SIGIL opens each top-level window in its own process. Menu objects and
// platform callbacks must stay on the same thread as the winit window.
pub(super) struct Bar {
    _root: Menu,
    #[cfg(target_os = "windows")]
    hwnd: isize,
}

impl Bar {
    pub(super) fn attach(
        _cc: &eframe::CreationContext<'_>,
        dispatch: Dispatch,
    ) -> Result<Self, String> {
        let root = Menu::new();
        #[cfg(target_os = "macos")]
        {
            use muda::PredefinedMenuItem as Standard;
            let app = Submenu::new(crate::brand::NAME, true);
            let settings = MenuItem::with_id("Settings", "Settings…", true, None);
            app.append_items(&[
                &Standard::about(None, None),
                &Standard::separator(),
                &settings,
                &Standard::separator(),
                &Standard::services(None),
                &Standard::separator(),
                &Standard::hide(None),
                &Standard::hide_others(None),
                &Standard::show_all(None),
                &Standard::separator(),
                &MenuItem::with_id("quit-app", "Quit SIGIL", true, None),
            ])
            .map_err(|e| e.to_string())?;
            root.append(&app).map_err(|e| e.to_string())?;
        }
        for &(title, items) in GROUPS {
            let group = Submenu::new(title, true);
            for &cmd in items {
                #[cfg(target_os = "macos")]
                if cmd == "Settings" {
                    continue;
                }
                let item = MenuItem::with_id(format!("{title}/{cmd}"), cmd, true, None);
                group.append(&item).map_err(|e| e.to_string())?;
            }
            root.append(&group).map_err(|e| e.to_string())?;
        }
        #[cfg(target_os = "windows")]
        let hwnd = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let RawWindowHandle::Win32(handle) =
                _cc.window_handle().map_err(|e| e.to_string())?.as_raw()
            else {
                return Err("Missing Win32 window handle".into());
            };
            let hwnd = handle.hwnd.get();
            // SAFETY: creation context supplies the live HWND owned by this UI thread.
            unsafe { root.init_for_hwnd(hwnd) }.map_err(|e| e.to_string())?;
            hwnd
        };
        #[cfg(target_os = "macos")]
        root.init_for_nsapp();
        let _ = MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            let id = event.id.0.as_str();
            if id == "quit-app" {
                // Preserve SIGIL's unsaved-file and pending-write checks.
                dispatch
                    .context
                    .send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                dispatch.submit(id.split_once('/').map_or(id, |(_, name)| name));
            }
        })));
        Ok(Self {
            _root: root,
            #[cfg(target_os = "windows")]
            hwnd,
        })
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        let _ = MenuEvent::set_event_handler(None);
        #[cfg(target_os = "macos")]
        self._root.remove_for_nsapp();
        #[cfg(target_os = "windows")]
        // SAFETY: the bar is removed in on_exit while winit still owns the HWND.
        unsafe {
            let _ = self._root.remove_for_hwnd(self.hwnd);
        }
    }
}
